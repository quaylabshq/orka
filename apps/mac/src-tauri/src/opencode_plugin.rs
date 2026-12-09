//! Orka's setup for OpenCode 2.4 or later. One explicit Install in Settings →
//! Connections writes, under OpenCode's global configuration folder:
//!
//! - `plugins/orka/index.ts`, the context plugin that runs Orka's hooks, and
//!   its `plugins/orka/orka-hook.json` sidecar, which names Orka's executable
//!   and profile and records every file Orka wrote with its digest;
//! - the plugin package's workflow skills as `skills/<name>/`, OpenCode's own
//!   global skills folder (not `~/.agents/skills`, which Codex also reads).
//!
//! It registers Orka's connector with the found CLI's own `mcp add --global`.
//! Orka reads OpenCode's JSON configuration to find that entry but never edits
//! it, and never reads OpenCode's data. Update and Remove act only on files the
//! sidecar records. OpenCode has no command that removes an MCP server, so
//! Remove leaves the connector registration in place.
use super::{parse_version, HostStatus, Status};
use crate::{
    db::{self, Result},
    native, opencode_sessions, packages, profiles,
    session_launcher::{self, Tool},
};
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, ErrorKind, Read},
    path::{Component, Path, PathBuf},
    process::Command,
    time::Duration,
};
use zip::ZipArchive;

const PLUGIN_FILE: &str = "plugins/orka/index.ts";
const SIDECAR: &str = "plugins/orka/orka-hook.json";
const BUNDLED_PLUGIN: &str = "orka/opencode/index.ts";
const BUNDLED_SKILLS: &str = "orka/skills/";
const SERVER: &str = "orka";
/// The global configuration files OpenCode reads, in the order its
/// `mcp add --global` picks the one to write.
const CONFIGS: [&str; 4] = [
    "opencode.json",
    "opencode.jsonc",
    ".opencode/opencode.json",
    ".opencode/opencode.jsonc",
];

/// OpenCode's global configuration folder for this environment.
fn config_dir() -> Result<PathBuf> {
    // Tests never read the developer's own configuration.
    let test_home = cfg!(debug_assertions) && std::env::var_os("ORKA_TEST_HOME").is_some();
    let configured = std::env::var_os("XDG_CONFIG_HOME").filter(|_| !test_home);
    Ok(config_folder(&db::home()?, configured))
}

/// `$XDG_CONFIG_HOME/opencode`, or `~/.config/opencode`. A relative
/// `XDG_CONFIG_HOME` would resolve against wherever Orka started, so
/// OpenCode's default stands instead.
fn config_folder(home: &Path, configured: Option<std::ffi::OsString>) -> PathBuf {
    configured
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".config"))
        .join("opencode")
}

/// The sidecar the plugin reads, plus Orka's record of what it installed.
#[derive(Deserialize, Serialize)]
struct Sidecar {
    command: String,
    profile: String,
    version: String,
    /// Each file Orka wrote, relative to OpenCode's configuration folder, with
    /// the SHA-256 of what it wrote.
    #[serde(default)]
    files: BTreeMap<String, String>,
    /// The connector command Orka registered, while it is still registered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    connector: Option<Vec<String>>,
}

enum Recorded {
    Missing,
    /// A sidecar Orka cannot read, which an update replaces.
    Unreadable,
    Found(Sidecar),
}

pub(super) struct OpenCode {
    /// OpenCode 2.4 or later. Older copies cannot load the plugin.
    cli: Option<PathBuf>,
    /// Only copies older than 2.4 are installed.
    outdated: bool,
    config: PathBuf,
    command: String,
    profile: String,
    version: Version,
    /// What Orka writes, relative to `config`.
    files: BTreeMap<String, Vec<u8>>,
}

impl OpenCode {
    pub(super) fn current() -> Result<Self> {
        let executable = crate::updates::executable().map_err(|e| e.to_string())?;
        let command = executable
            .to_str()
            .ok_or("Orka's installation path is not valid UTF-8")?;
        Self::new(
            opencode_sessions::binary(),
            opencode_sessions::only_unsupported(),
            config_dir()?,
            command,
            profiles::current(),
        )
    }

    fn new(
        cli: Option<PathBuf>,
        outdated: bool,
        config: PathBuf,
        command: &str,
        profile: &str,
    ) -> Result<Self> {
        let (mut archive, version) = super::bundle()?;
        Ok(Self {
            cli,
            outdated,
            config,
            command: command.to_owned(),
            profile: profile.to_owned(),
            version,
            files: bundled_files(&mut archive)?,
        })
    }

    /// The installed state, read from the sidecar, the files and OpenCode's
    /// configuration. `blocked` explains why this Orka cannot write its setup.
    pub(super) fn inspect(&self, blocked: Option<Status>) -> HostStatus {
        let host = |status, installed_version| HostStatus {
            host: Tool::OpenCode,
            status,
            installed_version,
        };
        if self.cli.is_none() {
            let status = if self.outdated {
                Status::HostUpdateRequired
            } else {
                Status::Unavailable
            };
            return host(status, None);
        }
        match self.recorded() {
            Recorded::Missing => host(blocked.unwrap_or(Status::NotInstalled), None),
            Recorded::Unreadable => host(blocked.unwrap_or(Status::UpdateAvailable), None),
            Recorded::Found(recorded) => {
                let installed = parse_version(&recorded.version);
                // A newer Orka's setup is left as it is.
                let newer = installed
                    .as_ref()
                    .is_some_and(|version| version.cmp_precedence(&self.version).is_gt());
                let status = if newer || self.matches(&recorded) {
                    Status::UpToDate
                } else {
                    blocked.unwrap_or(Status::UpdateAvailable)
                };
                host(status, installed.map(|version| version.to_string()))
            }
        }
    }

    /// Installs, or finishes an install that stopped partway.
    pub(super) fn install(&self, blocked: Option<Status>) -> HostStatus {
        let before = self.inspect(blocked);
        if !matches!(
            before.status,
            Status::NotInstalled | Status::UpdateAvailable
        ) {
            return before;
        }
        let applied = self.apply();
        let mut after = self.inspect(None);
        after.status = match (applied, after.status) {
            (Ok(()), Status::UpToDate) => Status::Installed,
            _ => Status::InstallError,
        };
        after
    }

    /// Checks the setup and, when `update` is set, refreshes an outdated one.
    pub(super) fn check_or_update(&self, update: bool, blocked: Option<Status>) -> HostStatus {
        let before = self.inspect(blocked);
        if !update || before.status != Status::UpdateAvailable {
            return before;
        }
        let applied = self.apply();
        let mut after = self.inspect(None);
        after.status = match (applied, after.status) {
            (Ok(()), Status::UpToDate) => Status::Updated,
            _ => Status::Error,
        };
        after
    }

    /// Removes the unchanged files Orka recorded and its sidecar. A file
    /// changed since Orka wrote it stays, and so does the connector entry.
    pub(super) fn remove(&self) -> Result<HostStatus> {
        let recorded = match self.recorded() {
            Recorded::Found(recorded) => recorded.files,
            // Without a readable record, only files identical to this Orka's.
            Recorded::Unreadable => self.sidecar(None).files,
            Recorded::Missing => BTreeMap::new(),
        };
        for (path, digest) in &recorded {
            self.remove_unchanged(path, Some(digest))?;
        }
        self.remove_unchanged(SIDECAR, None)?;
        Ok(self.inspect(None))
    }

    fn recorded(&self) -> Recorded {
        let path = self.config.join(SIDECAR);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == ErrorKind::NotFound => Recorded::Missing,
            Ok(metadata) if metadata.is_file() => fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .map_or(Recorded::Unreadable, Recorded::Found),
            _ => Recorded::Unreadable,
        }
    }

    fn sidecar(&self, connector: Option<Vec<String>>) -> Sidecar {
        Sidecar {
            command: self.command.clone(),
            profile: self.profile.clone(),
            version: self.version.to_string(),
            files: self
                .files
                .iter()
                .map(|(path, bytes)| (path.clone(), db::digest(bytes)))
                .collect(),
            connector,
        }
    }

    /// The bridge command OpenCode runs, like the one the plugin package
    /// writes for the other assistants.
    fn connector_command(&self) -> Vec<String> {
        let mut command = vec![self.command.clone(), "--orka-plugin".into()];
        if self.profile != "default" {
            command.extend(["--profile".into(), self.profile.clone()]);
        }
        command
    }

    /// Whether the installed setup is exactly this Orka's.
    fn matches(&self, recorded: &Sidecar) -> bool {
        let expected = self.sidecar(None);
        recorded.command == expected.command
            && recorded.profile == expected.profile
            && recorded.version == expected.version
            && recorded.files == expected.files
            && self
                .files
                .iter()
                .all(|(path, bytes)| self.read(path).is_some_and(|current| current == *bytes))
            && self
                .registered()
                .is_some_and(|entry| !self.stale_connector(&entry, recorded))
    }

    /// An entry Orka registered that names another Orka, such as one moved
    /// since. A different entry is the person's own and stays as it is.
    fn stale_connector(&self, entry: &Option<Vec<String>>, recorded: &Sidecar) -> bool {
        recorded.connector.is_some()
            && *entry == recorded.connector
            && entry.as_ref() != Some(&self.connector_command())
    }

    /// Orka's connector entry in OpenCode's global configuration, if any, as
    /// its command. The configuration is only read.
    fn registered(&self) -> Option<Option<Vec<String>>> {
        CONFIGS.iter().find_map(|name| {
            let text = fs::read_to_string(self.config.join(name)).ok()?;
            let config = jsonc(&text)?;
            let mcp = &config["mcp"];
            // `mcp.<name>` is the shape OpenCode 1.x wrote, which 2.4 still reads.
            let entry = [&mcp["servers"][SERVER], &mcp[SERVER]]
                .into_iter()
                .find(|entry| entry.is_object())?;
            Some(entry["command"].as_array().and_then(|parts| {
                parts
                    .iter()
                    .map(|part| part.as_str().map(str::to_owned))
                    .collect()
            }))
        })
    }

    /// Writes Orka's files and sidecar and registers the connector when it is
    /// missing or is an older one Orka registered.
    fn apply(&self) -> Result<()> {
        let cli = self.cli.as_ref().ok_or("OpenCode is unavailable")?;
        let recorded = match self.recorded() {
            Recorded::Found(recorded) => Some(recorded),
            _ => None,
        };
        // Orka's plugin folder is its own even when the record is missing.
        let wrote = |path: &str| {
            path.starts_with("plugins/orka/")
                || recorded
                    .as_ref()
                    .is_some_and(|recorded| recorded.files.contains_key(path))
        };
        fs::create_dir_all(&self.config).map_err(|e| e.to_string())?;
        let base = self.config.canonicalize().map_err(|e| e.to_string())?;
        // Never replace a file Orka didn't write.
        for (path, bytes) in &self.files {
            let target = owned(&base, path).ok_or("Invalid OpenCode plugin path")?;
            match fs::symlink_metadata(&target) {
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Ok(metadata)
                    if metadata.is_file()
                        && (wrote(path) || fs::read(&target).is_ok_and(|old| old == *bytes)) => {}
                _ => return Err(format!("{} belongs to another setup", target.display())),
            }
        }
        for (path, bytes) in &self.files {
            let target = base.join(path);
            packages::safe_directory(&base, target.parent().ok_or("Missing parent")?)?;
            if !fs::read(&target).is_ok_and(|old| old == *bytes) {
                db::atomic(&target, bytes)?;
            }
        }
        // Files an earlier package had and this one doesn't.
        for (path, digest) in recorded.iter().flat_map(|recorded| &recorded.files) {
            if !self.files.contains_key(path) {
                self.remove_unchanged(path, Some(digest))?;
            }
        }
        let expected = self.connector_command();
        let entry = self.registered();
        let stale = match (&entry, &recorded) {
            (Some(entry), Some(recorded)) => self.stale_connector(entry, recorded),
            _ => false,
        };
        // The sidecar records the files even if registering fails, so a later
        // update or removal still knows them.
        let registered = if entry.is_none() || stale {
            self.register(cli, &expected).and_then(|()| {
                self.registered()
                    .filter(|entry| entry.as_ref() == Some(&expected))
                    .map(|_| ())
                    .ok_or_else(|| "OpenCode did not register Orka's connector".to_owned())
            })
        } else {
            Ok(())
        };
        let connector = match self.registered().flatten() {
            Some(command) if command == expected => Some(command),
            Some(command)
                if recorded.as_ref().and_then(|r| r.connector.as_ref()) == Some(&command) =>
            {
                Some(command)
            }
            _ => None,
        };
        let sidecar =
            serde_json::to_vec_pretty(&self.sidecar(connector)).map_err(|e| e.to_string())?;
        db::atomic(&base.join(SIDECAR), &sidecar)?;
        registered
    }

    fn register(&self, cli: &Path, command: &[String]) -> Result<()> {
        let config_home = self
            .config
            .parent()
            .ok_or("Missing OpenCode configuration folder")?;
        let mut process = Command::new(cli);
        process
            .args(["mcp", "add", "--global", SERVER, "--"])
            .args(command)
            // The same folders Orka reads, so OpenCode writes the file Orka checks.
            .env("XDG_CONFIG_HOME", config_home)
            .env("XDG_DATA_HOME", opencode_sessions::data_home()?)
            .env("PATH", native::cli_path(cli))
            .current_dir("/");
        let output = session_launcher::output(&mut process, Duration::from_secs(12))?;
        if !output.status.success() {
            return Err("OpenCode couldn't register Orka's connector".into());
        }
        Ok(())
    }

    fn read(&self, relative: &str) -> Option<Vec<u8>> {
        let path = owned(&self.config, relative)?;
        fs::symlink_metadata(&path).ok()?.is_file().then_some(())?;
        fs::read(path).ok()
    }

    /// Removes one of Orka's files if it still has the recorded digest (any
    /// content without one), then its folders once they are empty.
    fn remove_unchanged(&self, relative: &str, digest: Option<&String>) -> Result<()> {
        let Some(path) = owned(&self.config, relative) else {
            return Ok(());
        };
        let unchanged = match self.read(relative) {
            Some(bytes) => digest.is_none_or(|digest| db::digest(&bytes) == *digest),
            None => false,
        };
        if unchanged {
            fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
        let stops = [
            self.config.clone(),
            self.config.join("plugins"),
            self.config.join("skills"),
        ];
        // `remove_dir` removes only an empty folder, and never a link.
        for folder in path.ancestors().skip(1) {
            if stops.iter().any(|stop| stop == folder) || fs::remove_dir(folder).is_err() {
                break;
            }
        }
        Ok(())
    }
}

/// `relative` inside `base` when it is one of Orka's paths: in its plugin
/// folder or a skill folder, with no link on the way.
fn owned(base: &Path, relative: &str) -> Option<PathBuf> {
    let parts: Vec<_> = Path::new(relative).components().collect();
    if parts.len() < 3
        || !parts
            .iter()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return None;
    }
    let first = parts[0].as_os_str();
    if !(first == "skills" || (first == "plugins" && parts[1].as_os_str() == "orka")) {
        return None;
    }
    let path = base.join(relative);
    let mut folder = base.to_path_buf();
    for part in &parts[..parts.len() - 1] {
        folder.push(part);
        match fs::symlink_metadata(&folder) {
            Ok(metadata) if !metadata.is_dir() => return None,
            _ => {}
        }
    }
    Some(path)
}

/// The plugin and skills Orka installs, from the package bundled with Orka.
fn bundled_files(archive: &mut ZipArchive<Cursor<&[u8]>>) -> Result<BTreeMap<String, Vec<u8>>> {
    const ERROR: &str = "The Orka plugin package is unavailable. Reinstall Orka and try again.";
    let mut files = BTreeMap::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|_| ERROR)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.enclosed_name().ok_or(ERROR)?;
        let name = name.to_str().ok_or(ERROR)?;
        let destination = if name == BUNDLED_PLUGIN {
            PLUGIN_FILE.to_owned()
        } else if let Some(skill) = name.strip_prefix(BUNDLED_SKILLS) {
            format!("skills/{skill}")
        } else {
            continue;
        };
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).map_err(|_| ERROR)?;
        files.insert(destination, bytes);
    }
    if !files.contains_key(PLUGIN_FILE) {
        return Err(ERROR.into());
    }
    Ok(files)
}

/// Reads JSON with comments and trailing commas, which OpenCode accepts.
fn jsonc(text: &str) -> Option<Value> {
    // Each pass copies strings unchanged and acts only outside them.
    fn pass(
        text: &str,
        mut act: impl FnMut(char, &mut std::iter::Peekable<std::str::Chars>, &mut String),
    ) -> String {
        let mut output = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        let mut quoted = false;
        while let Some(char) = chars.next() {
            if quoted {
                output.push(char);
                if char == '\\' {
                    output.extend(chars.next());
                } else if char == '"' {
                    quoted = false;
                }
            } else if char == '"' {
                quoted = true;
                output.push(char);
            } else {
                act(char, &mut chars, &mut output);
            }
        }
        output
    }
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let uncommented = pass(text, |char, chars, output| match (char, chars.peek()) {
        ('/', Some('/')) => {
            for next in chars.by_ref() {
                if next == '\n' {
                    output.push('\n');
                    break;
                }
            }
        }
        ('/', Some('*')) => {
            chars.next();
            let mut previous = ' ';
            for next in chars.by_ref() {
                if previous == '*' && next == '/' {
                    break;
                }
                previous = next;
            }
            output.push(' ');
        }
        _ => output.push(char),
    });
    let json = pass(&uncommented, |char, chars, output| {
        let trailing = char == ',' && {
            let mut ahead = chars.clone().skip_while(|next| next.is_whitespace());
            matches!(ahead.next(), Some('}' | ']'))
        };
        if !trailing {
            output.push(char);
        }
    });
    serde_json::from_str(&json).ok()
}

#[cfg(test)]
#[path = "opencode_plugin_tests.rs"]
mod tests;
