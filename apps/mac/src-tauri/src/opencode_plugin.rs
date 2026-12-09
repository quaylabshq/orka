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
//! sidecar records. A skill folder that differs from Orka's copy and that Orka
//! didn't write, or that changed since, is the person's and stays as it is.
//! OpenCode has no command that removes an MCP server, so Remove leaves the
//! connector registration in place, and once the person deletes it Orka
//! doesn't add it back.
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
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Cursor, ErrorKind, Read},
    os::unix::fs::MetadataExt,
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
    /// An `orka` connector entry was in place after an install. If it is gone
    /// later, the person deleted it, so Orka leaves it deleted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    connected: bool,
}

/// What an install or update writes.
#[derive(Default)]
struct Plan {
    /// Each file that differs from Orka's copy: its path relative to the
    /// configuration folder, the folder Orka may create folders under, and
    /// where it is written.
    writes: Vec<(String, PathBuf, PathBuf)>,
    /// Skill folders, relative to the configuration folder, left as they are.
    kept: BTreeSet<String>,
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
        let executable = crate::updates::executable()
            .map_err(|_| "Orka couldn’t find its own app. Reopen Orka and try again.")?;
        let command = executable.to_str().ok_or(
            "OpenCode can’t run Orka from its current folder. Move Orka to Applications and reopen it.",
        )?;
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
        let recorded = self.recorded();
        let installed = match &recorded {
            Recorded::Found(sidecar) => parse_version(&sidecar.version),
            _ => None,
        };
        let status = if self.cli.is_none() {
            if self.outdated {
                Status::HostUpdateRequired
            } else {
                Status::NotFound
            }
        } else {
            match &recorded {
                Recorded::Missing => blocked.unwrap_or(Status::NotInstalled),
                Recorded::Unreadable => blocked.unwrap_or(Status::UpdateAvailable),
                Recorded::Found(_) => {
                    // A newer Orka's setup is left as it is.
                    let newer = installed
                        .as_ref()
                        .is_some_and(|version| version.cmp_precedence(&self.version).is_gt());
                    if newer || self.matches(&recorded) {
                        Status::UpToDate
                    } else {
                        blocked.unwrap_or(Status::UpdateAvailable)
                    }
                }
            }
        };
        let mut host = HostStatus::new(
            Tool::OpenCode,
            status,
            installed.map(|version| version.to_string()),
        );
        host.removable = !matches!(recorded, Recorded::Missing);
        host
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
        self.finish(self.apply(), Status::Installed, Status::InstallError)
    }

    /// Checks the setup and, when `update` is set, refreshes an outdated one.
    pub(super) fn check_or_update(&self, update: bool, blocked: Option<Status>) -> HostStatus {
        let before = self.inspect(blocked);
        if !update || before.status != Status::UpdateAvailable {
            return before;
        }
        self.finish(self.apply(), Status::Updated, Status::Error)
    }

    /// The state after an install or update, with what Orka left alone or why
    /// it couldn't finish.
    fn finish(
        &self,
        applied: Result<BTreeSet<String>>,
        done: Status,
        failed: Status,
    ) -> HostStatus {
        let mut after = self.inspect(None);
        match applied {
            Ok(kept) if after.status == Status::UpToDate => {
                after.status = done;
                after.kept = kept
                    .iter()
                    .map(|folder| shown(&self.config.join(folder)))
                    .collect();
            }
            Ok(_) => after.status = failed,
            Err(reason) => {
                after.status = failed;
                after.message = Some(reason);
            }
        }
        after
    }

    /// Removes the unchanged files Orka recorded and its sidecar. A file
    /// changed since Orka wrote it stays, and so does the connector entry.
    /// The result lists what is left under Orka's names.
    pub(super) fn remove(&self) -> Result<HostStatus> {
        let recorded = match self.recorded() {
            Recorded::Found(recorded) => recorded.files,
            // Without a readable record, only files identical to this Orka's.
            Recorded::Unreadable => self.sidecar(&BTreeSet::new(), None, false).files,
            Recorded::Missing => BTreeMap::new(),
        };
        for (path, digest) in &recorded {
            self.remove_unchanged(path, Some(digest))?;
        }
        self.remove_unchanged(SIDECAR, None)?;
        let mut status = self.inspect(None);
        status.kept = recorded
            .keys()
            .chain(self.files.keys())
            .filter(|path| {
                owned(&self.config, path).is_ok_and(|(_, path)| fs::symlink_metadata(path).is_ok())
            })
            .map(|path| skill_folder(path).unwrap_or(path.as_str()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|path| shown(&self.config.join(path)))
            .collect();
        Ok(status)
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

    /// The record of this Orka's setup, without the skill folders it kept.
    fn sidecar(
        &self,
        kept: &BTreeSet<String>,
        connector: Option<Vec<String>>,
        connected: bool,
    ) -> Sidecar {
        Sidecar {
            command: self.command.clone(),
            profile: self.profile.clone(),
            version: self.version.to_string(),
            files: self
                .files
                .iter()
                .filter(|(path, _)| !in_kept(kept, path))
                .map(|(path, bytes)| (path.clone(), db::digest(bytes)))
                .collect(),
            connector,
            connected,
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

    /// Whether the installed setup is exactly this Orka's, apart from the
    /// skill folders it leaves to the person.
    fn matches(&self, recorded: &Recorded) -> bool {
        let Recorded::Found(sidecar) = recorded else {
            return false;
        };
        let Ok(plan) = self.plan(&self.config, recorded) else {
            return false;
        };
        let expected = self.sidecar(&plan.kept, None, false);
        let files = sidecar
            .files
            .iter()
            .filter(|(path, _)| !in_kept(&plan.kept, path));
        sidecar.command == expected.command
            && sidecar.profile == expected.profile
            && sidecar.version == expected.version
            && files.eq(&expected.files)
            && plan.writes.is_empty()
            && match self.registered() {
                Some(entry) => !self.stale_connector(&entry, sidecar),
                None => sidecar.connected,
            }
    }

    /// Which of Orka's files an install or update writes into `base`. A file
    /// in the way is replaced only when it is Orka's: in the plugin folder,
    /// while Orka's sidecar is there; in a skill folder, while it is
    /// unchanged since Orka wrote it. A skill folder with any other differing
    /// file is kept as it is. Anything else in the way stops the install.
    fn plan(&self, base: &Path, recorded: &Recorded) -> Result<Plan> {
        let mut plan = Plan::default();
        for (path, bytes) in &self.files {
            let (root, target) = owned(base, path)?;
            let current = match fs::symlink_metadata(&target) {
                Err(error) if error.kind() == ErrorKind::NotFound => None,
                Ok(metadata) if metadata.is_file() => {
                    Some(fs::read(&target).map_err(|_| unreadable(&self.config.join(path)))?)
                }
                _ => {
                    return Err(format!(
                        "{} isn’t a regular file, so Orka won’t replace it. Move it away, then try again.",
                        shown(&self.config.join(path))
                    ))
                }
            };
            if current.as_ref() == Some(bytes) {
                continue;
            }
            let ours = current.is_none_or(|current| match (skill_folder(path), recorded) {
                (None, recorded) => !matches!(recorded, Recorded::Missing),
                (Some(_), Recorded::Found(sidecar)) => sidecar
                    .files
                    .get(path)
                    .is_some_and(|digest| *digest == db::digest(&current)),
                (Some(_), _) => false,
            });
            if ours {
                plan.writes.push((path.clone(), root, target));
            } else if let Some(folder) = skill_folder(path) {
                plan.kept.insert(folder.to_owned());
            } else {
                return Err(format!(
                    "OpenCode already has a plugin at {} that Orka didn’t install. Move it away, then try again.",
                    shown(&self.config.join(path))
                ));
            }
        }
        plan.writes.retain(|(path, ..)| !in_kept(&plan.kept, path));
        Ok(plan)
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
    /// missing, unless the person deleted it, or is an older one Orka
    /// registered. Returns the skill folders it kept.
    fn apply(&self) -> Result<BTreeSet<String>> {
        let cli = self
            .cli
            .as_ref()
            .ok_or("OpenCode 2.4 or later isn’t installed.")?;
        let recorded = self.recorded();
        fs::create_dir_all(&self.config).map_err(|_| unwritable(&self.config))?;
        let base = self
            .config
            .canonicalize()
            .map_err(|_| unwritable(&self.config))?;
        let plan = self.plan(&base, &recorded)?;
        for (path, root, target) in &plan.writes {
            let parent = target.parent().ok_or("Missing parent")?;
            packages::safe_directory(root, parent).map_err(|_| unwritable(parent))?;
            db::atomic(target, &self.files[path]).map_err(|_| unwritable(target))?;
        }
        let recorded = match recorded {
            Recorded::Found(recorded) => Some(recorded),
            _ => None,
        };
        // Files an earlier package had and this one doesn't.
        for (path, digest) in recorded.iter().flat_map(|recorded| &recorded.files) {
            if !self.files.contains_key(path) && !in_kept(&plan.kept, path) {
                self.remove_unchanged(path, Some(digest))?;
            }
        }
        let expected = self.connector_command();
        let entry = self.registered();
        let connected = recorded.as_ref().is_some_and(|recorded| recorded.connected);
        let stale = match (&entry, &recorded) {
            (Some(entry), Some(recorded)) => self.stale_connector(entry, recorded),
            _ => false,
        };
        // The sidecar records the files even if registering fails, so a later
        // update or removal still knows them.
        let registered = if (entry.is_none() && !connected) || stale {
            self.register(cli, &expected).and_then(|()| {
                self.registered()
                    .filter(|entry| entry.as_ref() == Some(&expected))
                    .map(|_| ())
                    .ok_or_else(|| {
                        "OpenCode didn’t add Orka’s connector to its configuration. Try again."
                            .to_owned()
                    })
            })
        } else {
            Ok(())
        };
        let entry = self.registered();
        let connector = match entry.clone().flatten() {
            Some(command) if command == expected => Some(command),
            Some(command)
                if recorded.as_ref().and_then(|r| r.connector.as_ref()) == Some(&command) =>
            {
                Some(command)
            }
            _ => None,
        };
        let sidecar = self.sidecar(&plan.kept, connector, connected || entry.is_some());
        let sidecar = serde_json::to_vec_pretty(&sidecar).map_err(|e| e.to_string())?;
        let (_, target) = owned(&base, SIDECAR)?;
        db::atomic(&target, &sidecar).map_err(|_| unwritable(&target))?;
        registered.map(|()| plan.kept)
    }

    fn register(&self, cli: &Path, command: &[String]) -> Result<()> {
        const ERROR: &str =
            "OpenCode couldn’t add Orka’s connector. Check that OpenCode opens, then try again.";
        let config_home = self
            .config
            .parent()
            .ok_or("Missing OpenCode configuration folder")?;
        let mut process = Command::new(cli);
        process
            .args(["mcp", "add", "--global", SERVER, "--"])
            .args(command)
            // The same folders Orka reads, so OpenCode writes the file Orka
            // checks. OpenCode prefers `OPENCODE_CONFIG_DIR` to both.
            .env("XDG_CONFIG_HOME", config_home)
            .env("XDG_DATA_HOME", opencode_sessions::data_home()?)
            .env_remove("OPENCODE_CONFIG_DIR")
            .env("PATH", native::cli_path(cli))
            .current_dir("/");
        let output =
            session_launcher::output(&mut process, Duration::from_secs(12)).map_err(|_| ERROR)?;
        if !output.status.success() {
            return Err(ERROR.into());
        }
        Ok(())
    }

    fn read(&self, relative: &str) -> Option<Vec<u8>> {
        let (_, path) = owned(&self.config, relative).ok()?;
        fs::symlink_metadata(&path).ok()?.is_file().then_some(())?;
        fs::read(path).ok()
    }

    /// Removes one of Orka's files if it still has the recorded digest (any
    /// content without one), then its folders once they are empty.
    fn remove_unchanged(&self, relative: &str, digest: Option<&String>) -> Result<()> {
        let Ok((root, path)) = owned(&self.config, relative) else {
            return Ok(());
        };
        let unchanged = match self.read(relative) {
            Some(bytes) => digest.is_none_or(|digest| db::digest(&bytes) == *digest),
            None => false,
        };
        if unchanged {
            fs::remove_file(&path).map_err(|_| {
                format!(
                    "Orka couldn’t remove {}. Check that you can change that folder, then try again.",
                    shown(&self.config.join(relative))
                )
            })?;
        }
        let stops = [
            root,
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

/// Where `relative`, one of Orka's paths in its plugin folder or a skill
/// folder, is under `base`, and the folder Orka may create folders under.
///
/// `skills/` and `plugins/` themselves may be links, as dotfile setups often
/// make them, when they lead to a folder the person owns: only they, and
/// administrators, can change what is in it. Every folder below and the file
/// itself must be real, so a link planted there can't send Orka's writes or
/// removals anywhere else.
fn owned(base: &Path, relative: &str) -> Result<(PathBuf, PathBuf)> {
    const INVALID: &str = "The Orka plugin package is unavailable. Reinstall Orka and try again.";
    let parts: Vec<_> = Path::new(relative).components().collect();
    if parts.len() < 3
        || !parts
            .iter()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err(INVALID.into());
    }
    let first = parts[0].as_os_str();
    if !(first == "skills" || (first == "plugins" && parts[1].as_os_str() == "orka")) {
        return Err(INVALID.into());
    }
    let top = base.join(first);
    let not_folder = |path: &Path| {
        format!(
            "{} is a link or a file where Orka needs a folder, so Orka won’t install there. Move it away, then try again.",
            shown(path)
        )
    };
    let (root, mut folder) = match fs::symlink_metadata(&top) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            let person = unsafe { libc::geteuid() };
            let target = fs::canonicalize(&top)
                .ok()
                .filter(|target| {
                    fs::metadata(target).is_ok_and(|meta| meta.is_dir() && meta.uid() == person)
                })
                .ok_or_else(|| {
                    format!(
                        "{} links to a folder that is missing or that you don’t own, so Orka won’t install there.",
                        shown(&top)
                    )
                })?;
            (target.clone(), target)
        }
        Ok(metadata) if !metadata.is_dir() => return Err(not_folder(&top)),
        _ => (base.to_path_buf(), top),
    };
    for part in &parts[1..parts.len() - 1] {
        folder.push(part);
        if fs::symlink_metadata(&folder).is_ok_and(|metadata| !metadata.is_dir()) {
            return Err(not_folder(&folder));
        }
    }
    Ok((root, folder.join(parts[parts.len() - 1])))
}

/// The skill folder, like `skills/orka-operate`, that holds `path`.
fn skill_folder(path: &str) -> Option<&str> {
    let name = path.strip_prefix("skills/")?;
    Some(&path[.."skills/".len() + name.find('/')?])
}

fn in_kept(kept: &BTreeSet<String>, path: &str) -> bool {
    skill_folder(path).is_some_and(|folder| kept.contains(folder))
}

/// `path` as people read it, with their home folder as `~`.
fn shown(path: &Path) -> String {
    match db::home()
        .ok()
        .and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf))
    {
        Some(relative) => Path::new("~").join(relative).display().to_string(),
        None => path.display().to_string(),
    }
}

fn unwritable(path: &Path) -> String {
    format!(
        "Orka couldn’t write to {}. Check that you can change that folder, then try again.",
        shown(path)
    )
}

fn unreadable(path: &Path) -> String {
    format!(
        "Orka couldn’t read {}. Check its permissions, then try again.",
        shown(path)
    )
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
