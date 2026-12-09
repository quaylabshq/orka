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

/// What stops an install, update or removal of Orka's OpenCode setup.
enum Problem {
    /// A link or a file where Orka needs a folder.
    NotFolder(PathBuf),
    /// `skills/` or `plugins/` links to a folder that is missing or that
    /// isn't the person's.
    ForeignLink(PathBuf),
    /// `skills/` or `plugins/` links into the second folder, which another
    /// assistant reads.
    SharedLink(PathBuf, PathBuf),
    /// Something other than a regular file where Orka writes a file.
    NotFile(PathBuf),
    /// A plugin under Orka's name that Orka didn't install.
    OtherPlugin(PathBuf),
    CreateFolder(PathBuf),
    Read(PathBuf),
    Write(PathBuf),
    Delete(PathBuf),
    /// OpenCode's CLI failed to add the connector.
    Register,
    /// OpenCode's CLI ran, but the connector isn't in its configuration.
    Unregistered,
    Unsupported,
    Package,
    Other(String),
}

impl From<String> for Problem {
    fn from(error: String) -> Self {
        Self::Other(error)
    }
}

impl Problem {
    /// What Settings shows, in words people can act on, while installing or
    /// updating, or when `removing`. Every message about Orka's OpenCode
    /// files is written here.
    fn explain(&self, removing: bool) -> String {
        let into = if removing {
            "delete files in"
        } else {
            "write into"
        };
        let parent = |path: &Path| shown(path.parent().unwrap_or(path));
        match self {
            Self::NotFolder(path) => format!(
                "Orka won’t {into} {}, because it’s a link or a file, not a folder. Move it away, then try again.",
                shown(path)
            ),
            Self::ForeignLink(link) => format!(
                "Orka won’t {into} {}, because it links to a folder that is missing or that you don’t own. Move it away, then try again.",
                shown(link)
            ),
            Self::SharedLink(link, folder) if removing => format!(
                "Orka won’t {into} {}, because it links into {}, which another assistant also reads. Move it away, then try again.",
                shown(link),
                shown(folder)
            ),
            Self::SharedLink(link, folder) => format!(
                "Orka won’t {into} {}, because it links into {}, which another assistant also reads. Link it to a different folder, then try again.",
                shown(link),
                shown(folder)
            ),
            Self::NotFile(path) => format!(
                "{} isn’t a regular file, so Orka won’t replace it. Move it away, then try again.",
                shown(path)
            ),
            Self::OtherPlugin(path) => format!(
                "OpenCode already has a plugin at {} that Orka didn’t install. Move it away, then try again.",
                shown(path)
            ),
            Self::CreateFolder(folder) => format!(
                "Couldn’t create the folder {}. Check that you can change {}, then try again.",
                shown(folder),
                shown(
                    folder
                        .ancestors()
                        .skip(1)
                        .find(|ancestor| ancestor.is_dir())
                        .unwrap_or(folder)
                )
            ),
            Self::Read(file) => format!(
                "Couldn’t read {}. Check its permissions, then try again.",
                shown(file)
            ),
            Self::Write(file) => format!(
                "Couldn’t write {}. Check that you can change {}, then try again.",
                shown(file),
                parent(file)
            ),
            Self::Delete(file) => format!(
                "Couldn’t delete {}. Check that you can change {}, then try again.",
                shown(file),
                parent(file)
            ),
            Self::Register => {
                "OpenCode couldn’t add Orka’s connector. Check that OpenCode opens, then try again."
                    .into()
            }
            Self::Unregistered => {
                "OpenCode didn’t add Orka’s connector to its configuration. Try again.".into()
            }
            Self::Unsupported => "OpenCode 2.4 or later isn’t installed.".into(),
            Self::Package => {
                "The Orka plugin package is unavailable. Reinstall Orka and try again.".into()
            }
            Self::Other(error) => error.clone(),
        }
    }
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
            files: bundled_files(&mut archive).map_err(|problem| problem.explain(false))?,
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
        applied: std::result::Result<BTreeSet<String>, Problem>,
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
            Err(problem) => {
                after.status = failed;
                after.message = Some(problem.explain(false));
            }
        }
        after
    }

    /// Removes the unchanged files Orka recorded and its sidecar. A file
    /// changed since Orka wrote it stays, and so does the connector entry.
    /// The result lists what is left under Orka's names. A path Orka can't
    /// safely reach fails the removal once the rest is removed, and keeps the
    /// sidecar, so Settings never reports a plugin removed that still runs.
    pub(super) fn remove(&self) -> Result<HostStatus> {
        let recorded = self.recorded();
        let files = match &recorded {
            Recorded::Found(sidecar) => sidecar.files.clone(),
            // Without a readable record, only files identical to this Orka's.
            Recorded::Unreadable => self.sidecar(&BTreeSet::new(), false).files,
            Recorded::Missing => BTreeMap::new(),
        };
        let removing = |problem: Problem| problem.explain(true);
        let mut refused = None;
        for (path, digest) in &files {
            match owned(&self.config, path) {
                // No Orka records such a path, so it isn't Orka's to delete.
                Err(Problem::Package) => continue,
                Err(problem) => {
                    refused = refused.or(Some(problem));
                    continue;
                }
                Ok(_) => {}
            }
            self.remove_unchanged(path, Some(digest))
                .map_err(removing)?;
        }
        if let Some(problem) = refused {
            return Err(removing(problem));
        }
        if !matches!(recorded, Recorded::Missing) {
            self.remove_unchanged(SIDECAR, None).map_err(removing)?;
        }
        let mut status = self.inspect(None);
        status.kept = files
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
    fn sidecar(&self, kept: &BTreeSet<String>, connected: bool) -> Sidecar {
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
        let expected = self.sidecar(&plan.kept, false);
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
                Some(entry) => !self.stale_connector(&entry),
                None => sidecar.connected,
            }
    }

    /// Which of Orka's files an install or update writes into `base`. A file
    /// in the way is replaced only when it is Orka's: in the plugin folder,
    /// while Orka's sidecar is there; in a skill folder, while it is
    /// unchanged since Orka wrote it. A skill folder with any other differing
    /// file is kept as it is. Anything else in the way stops the install.
    fn plan(&self, base: &Path, recorded: &Recorded) -> std::result::Result<Plan, Problem> {
        let mut plan = Plan::default();
        for (path, bytes) in &self.files {
            let (root, target) = owned(base, path)?;
            let current = match fs::symlink_metadata(&target) {
                Err(error) if error.kind() == ErrorKind::NotFound => None,
                Ok(metadata) if metadata.is_file() => {
                    Some(fs::read(&target).map_err(|_| Problem::Read(target.clone()))?)
                }
                _ => return Err(Problem::NotFile(target)),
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
                return Err(Problem::OtherPlugin(target));
            }
        }
        plan.writes.retain(|(path, ..)| !in_kept(&plan.kept, path));
        Ok(plan)
    }

    /// An `orka` entry that runs an Orka app with this profile's arguments
    /// from another location, such as one that has moved since it was
    /// registered. Any other entry, including a remote connector or one for
    /// another profile, is the person's and stays as it is.
    fn stale_connector(&self, entry: &Option<Vec<String>>) -> bool {
        let expected = self.connector_command();
        entry.as_ref().is_some_and(|command| {
            *command != expected
                && command.get(1..) == expected.get(1..)
                && matches!(
                    Path::new(&command[0])
                        .file_name()
                        .and_then(|name| name.to_str()),
                    Some("portable-workspace-mac" | "orka-desktop")
                )
        })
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
    /// missing, unless the person deleted it, or when it runs Orka from an
    /// old location. Returns the skill folders it kept.
    fn apply(&self) -> std::result::Result<BTreeSet<String>, Problem> {
        let cli = self.cli.as_ref().ok_or(Problem::Unsupported)?;
        let recorded = self.recorded();
        let base = fs::create_dir_all(&self.config)
            .and_then(|()| self.config.canonicalize())
            .map_err(|_| Problem::CreateFolder(self.config.clone()))?;
        let plan = self.plan(&base, &recorded)?;
        let recorded = match recorded {
            Recorded::Found(recorded) => Some(recorded),
            _ => None,
        };
        let previous = recorded.as_ref().map(|recorded| &recorded.files);
        let connected = recorded.as_ref().is_some_and(|recorded| recorded.connected);
        // The record starts as what is on disk now: each file Orka will
        // replace keeps its recorded digest until it is written.
        let mut sidecar = self.sidecar(&plan.kept, connected);
        for (path, ..) in &plan.writes {
            match previous.and_then(|files| files.get(path)) {
                Some(digest) => sidecar.files.insert(path.clone(), digest.clone()),
                None => sidecar.files.remove(path),
            };
        }
        let obsolete: Vec<_> = previous
            .into_iter()
            .flatten()
            .filter(|(path, _)| !self.files.contains_key(*path) && !in_kept(&plan.kept, path))
            .collect();
        sidecar.files.extend(
            obsolete
                .iter()
                .map(|(path, digest)| (path.to_string(), digest.to_string())),
        );
        let before = sidecar.files.clone();
        let outcome = self.write(cli, &plan, &obsolete, &mut sidecar);
        sidecar.connected = connected || self.registered().is_some();
        if outcome.is_err() {
            // Not yet this version, so neither this nor an older Orka takes
            // the setup for a finished one.
            sidecar.version = recorded
                .as_ref()
                .map(|recorded| recorded.version.clone())
                .unwrap_or_default();
        }
        // Even after a failure, record the files Orka wrote so far, so an
        // update or removal still recognizes them.
        let saved = if outcome.is_ok() || recorded.is_some() || sidecar.files != before {
            let (_, target) = owned(&base, SIDECAR)?;
            let bytes = serde_json::to_vec_pretty(&sidecar).map_err(|e| e.to_string())?;
            db::atomic(&target, &bytes).map_err(|_| Problem::Write(target))
        } else {
            Ok(())
        };
        outcome.and(saved).map(|()| plan.kept)
    }

    /// The steps of `apply` after planning. `sidecar.files` follows each file
    /// written or removed.
    fn write(
        &self,
        cli: &Path,
        plan: &Plan,
        obsolete: &[(&String, &String)],
        sidecar: &mut Sidecar,
    ) -> std::result::Result<(), Problem> {
        for (path, root, target) in &plan.writes {
            let parent = target.parent().ok_or(Problem::Package)?;
            packages::safe_directory(root, parent)
                .map_err(|_| Problem::CreateFolder(parent.to_path_buf()))?;
            db::atomic(target, &self.files[path]).map_err(|_| Problem::Write(target.clone()))?;
            sidecar
                .files
                .insert(path.clone(), db::digest(&self.files[path]));
        }
        // Files an earlier package had and this one doesn't.
        for (path, digest) in obsolete {
            self.remove_unchanged(path, Some(*digest))?;
            sidecar.files.remove(*path);
        }
        let entry = self.registered();
        let stale = entry
            .as_ref()
            .is_some_and(|entry| self.stale_connector(entry));
        if (entry.is_none() && !sidecar.connected) || stale {
            let expected = self.connector_command();
            self.register(cli, &expected)?;
            self.registered()
                .filter(|entry| entry.as_ref() == Some(&expected))
                .ok_or(Problem::Unregistered)?;
        }
        Ok(())
    }

    fn register(&self, cli: &Path, command: &[String]) -> std::result::Result<(), Problem> {
        let config_home = self.config.parent().ok_or(Problem::Register)?;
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
        let output = session_launcher::output(&mut process, Duration::from_secs(12))
            .map_err(|_| Problem::Register)?;
        if !output.status.success() {
            return Err(Problem::Register);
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
    fn remove_unchanged(
        &self,
        relative: &str,
        digest: Option<&String>,
    ) -> std::result::Result<(), Problem> {
        let (root, path) = owned(&self.config, relative)?;
        let unchanged = match self.read(relative) {
            Some(bytes) => digest.is_none_or(|digest| db::digest(&bytes) == *digest),
            None => false,
        };
        if unchanged {
            fs::remove_file(&path).map_err(|_| Problem::Delete(path.clone()))?;
        }
        let stops = [
            root,
            self.config
                .join(Path::new(relative).iter().next().unwrap_or_default()),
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

/// Where `relative`, a file inside a folder of OpenCode's configuration that
/// this or another Orka version writes, is under `base`, and the folder Orka
/// may create folders under. Every folder below the top one, and the file
/// itself, must be real, so a link planted there can't send Orka's writes or
/// removals anywhere else.
fn owned(base: &Path, relative: &str) -> std::result::Result<(PathBuf, PathBuf), Problem> {
    let parts: Vec<_> = Path::new(relative).components().collect();
    if parts.len() < 2
        || !parts
            .iter()
            .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err(Problem::Package);
    }
    let top = base.join(parts[0]);
    let (root, mut folder) = match fs::symlink_metadata(&top) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            let target = linked_folder(&top)?;
            (target.clone(), target)
        }
        Ok(metadata) if !metadata.is_dir() => return Err(Problem::NotFolder(top)),
        _ => (base.to_path_buf(), top),
    };
    for part in &parts[1..parts.len() - 1] {
        folder.push(part);
        if fs::symlink_metadata(&folder).is_ok_and(|metadata| !metadata.is_dir()) {
            return Err(Problem::NotFolder(folder));
        }
    }
    Ok((root, folder.join(parts[parts.len() - 1])))
}

/// Where a linked `skills/` or `plugins/` folder leads, when Orka may follow
/// it. Dotfile setups often link these folders, so Orka follows a link to a
/// folder the person owns, which only they and administrators can change.
/// It refuses one that leads into a folder another assistant reads, where
/// Orka's OpenCode skills would load in that assistant too.
fn linked_folder(link: &Path) -> std::result::Result<PathBuf, Problem> {
    let person = unsafe { libc::geteuid() };
    let target = fs::canonicalize(link)
        .ok()
        .filter(|target| {
            fs::metadata(target).is_ok_and(|meta| meta.is_dir() && meta.uid() == person)
        })
        .ok_or_else(|| Problem::ForeignLink(link.to_path_buf()))?;
    let assistant_folders = crate::global_skills::roots()
        .unwrap_or_default()
        .into_iter()
        .map(|(_, root)| Ok(root))
        .chain([native::codex_home(), native::claude_home()]);
    for folder in assistant_folders.flatten() {
        // A folder that doesn't exist can't hold the link's target.
        if fs::canonicalize(&folder).is_ok_and(|folder| target.starts_with(folder)) {
            return Err(Problem::SharedLink(link.to_path_buf(), folder));
        }
    }
    Ok(target)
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

/// The plugin and skills Orka installs, from the package bundled with Orka.
fn bundled_files(
    archive: &mut ZipArchive<Cursor<&[u8]>>,
) -> std::result::Result<BTreeMap<String, Vec<u8>>, Problem> {
    let mut files = BTreeMap::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|_| Problem::Package)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.enclosed_name().ok_or(Problem::Package)?;
        let name = name.to_str().ok_or(Problem::Package)?;
        let destination = if name == BUNDLED_PLUGIN {
            PLUGIN_FILE.to_owned()
        } else if let Some(skill) = name.strip_prefix(BUNDLED_SKILLS) {
            format!("skills/{skill}")
        } else {
            continue;
        };
        let mut bytes = Vec::new();
        entry
            .read_to_end(&mut bytes)
            .map_err(|_| Problem::Package)?;
        files.insert(destination, bytes);
    }
    if !files.contains_key(PLUGIN_FILE) {
        return Err(Problem::Package);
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
