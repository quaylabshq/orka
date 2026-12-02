use crate::{
    db::{self, Result},
    native,
    session_launcher::{self, Tool},
};
use fs2::FileExt;
use semver::Version;
use serde::Serialize;
use serde_json::Value;
use std::{
    ffi::CString,
    fs::{self, File, OpenOptions},
    io::Cursor,
    os::unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};
use zip::ZipArchive;

const BUNDLE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/orka-plugin.zip"));
const MARKETPLACE: &str = "orka-production";
const PLUGIN_ID: &str = "orka@orka-production";
const PLUGIN_PATH: &str = "plugins/orka";
const CLAUDE_MANIFEST: &str = ".claude-plugin/plugin.json";
const CODEX_MANIFEST: &str = ".codex-plugin/plugin.json";
const CATALOGS: [&str; 2] = [
    ".claude-plugin/marketplace.json",
    ".agents/plugins/marketplace.json",
];
const BRIDGE: &str = "/Applications/Orka.app/Contents/MacOS/portable-workspace-mac";

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    NotInstalled,
    UpdateAvailable,
    UpToDate,
    ManagedElsewhere,
    Unavailable,
    Disabled,
    Updated,
    Error,
    Installed,
    InstallError,
    MarketplaceConflict,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostStatus {
    host: Tool,
    status: Status,
    installed_version: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginUpdates {
    bundled_version: String,
    hosts: [HostStatus; 2],
}

struct Assistant {
    tool: Tool,
    binary: Option<PathBuf>,
}

#[derive(PartialEq)]
enum Marketplace {
    Unregistered,
    Local,
    Other,
}

enum PluginAction {
    Install,
    Update,
}

impl Assistant {
    fn command(&self, args: &[&str]) -> Result<Value> {
        let binary = self.binary.as_ref().ok_or("Assistant CLI unavailable")?;
        let mut command = Command::new(binary);
        session_launcher::native_home(&mut command, self.tool)?;
        command
            .current_dir("/")
            .env("PATH", native::cli_path(binary))
            .arg("plugin")
            .args(args);
        let output = session_launcher::output(&mut command, Duration::from_secs(12))?;
        if !output.status.success() {
            return Err("Assistant could not manage the plugin".into());
        }
        serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())
    }

    fn inspect(&self, root: &Path, bundled: &Version, source: Option<&Version>) -> HostStatus {
        let mut result = HostStatus {
            host: self.tool,
            status: Status::Unavailable,
            installed_version: None,
        };
        let id_key = match self.tool {
            Tool::Codex => "pluginId",
            Tool::Claude => "id",
            Tool::Pi => unreachable!(),
        };
        let Ok(list) = self.command(&["list", "--json"]) else {
            return result;
        };
        let entries = match self.tool {
            Tool::Codex => list["installed"].as_array(),
            Tool::Claude => list.as_array(),
            Tool::Pi => unreachable!(),
        };
        let Some(entries) = entries else {
            return result;
        };
        let mut matching = entries.iter().filter(|entry| entry[id_key] == PLUGIN_ID);
        let entry = match self.tool {
            Tool::Codex => matching.next(),
            Tool::Claude => matching.find(|entry| entry["scope"] == "user"),
            Tool::Pi => unreachable!(),
        };
        let Some(entry) = entry else {
            result.status = if entries.iter().any(|entry| {
                entry[id_key]
                    .as_str()
                    .is_some_and(|id| id.starts_with("orka@"))
            }) {
                Status::ManagedElsewhere
            } else {
                match self.marketplace(root) {
                    Ok(Marketplace::Other) => Status::MarketplaceConflict,
                    Ok(_) if source.is_some() || path_missing(root) => Status::NotInstalled,
                    _ => Status::Unavailable,
                }
            };
            return result;
        };
        let Some(version) = entry["version"].as_str().and_then(parse_version) else {
            return result;
        };
        result.installed_version = Some(version.to_string());
        let Some(source) = source else {
            result.status = Status::ManagedElsewhere;
            return result;
        };
        let Ok(owns_install) = self.uses_marketplace(entry, root) else {
            return result;
        };
        if !owns_install {
            result.status = Status::ManagedElsewhere;
        } else if version.cmp_precedence(bundled).is_ge() {
            result.status = Status::UpToDate;
        } else if source.cmp_precedence(bundled).is_gt() {
            result.status = Status::ManagedElsewhere;
        } else if self.tool == Tool::Codex && entry["enabled"].as_bool() != Some(true) {
            // Codex's supported install command always enables the plugin.
            result.status = Status::Disabled;
        } else {
            result.status = Status::UpdateAvailable;
        }
        result
    }

    fn marketplace(&self, root: &Path) -> Result<Marketplace> {
        let list = self.command(&["marketplace", "list", "--json"])?;
        let markets = match self.tool {
            Tool::Codex => list["marketplaces"].as_array(),
            Tool::Claude => list.as_array(),
            Tool::Pi => unreachable!(),
        }
        .ok_or("Couldn’t read configured marketplaces.")?;
        let mut matching = markets
            .iter()
            .filter(|market| market["name"] == MARKETPLACE);
        let Some(market) = matching.next() else {
            return Ok(Marketplace::Unregistered);
        };
        let local = match self.tool {
            Tool::Codex => {
                market["marketplaceSource"]["sourceType"] == "local"
                    && same_path(&market["marketplaceSource"]["source"], root)
                    && same_path(&market["root"], root)
            }
            Tool::Claude => {
                market["source"] == "directory"
                    && same_path(&market["path"], root)
                    && same_path(&market["installLocation"], root)
            }
            Tool::Pi => unreachable!(),
        };
        Ok(if local && matching.next().is_none() {
            Marketplace::Local
        } else {
            Marketplace::Other
        })
    }

    fn uses_marketplace(&self, entry: &Value, root: &Path) -> Result<bool> {
        let source = root.join(PLUGIN_PATH);
        let uses_source = match self.tool {
            Tool::Codex => {
                entry["source"]["source"] == "local" && same_path(&entry["source"]["path"], &source)
            }
            Tool::Claude => same_path(&entry["readFromFolder"], &source),
            Tool::Pi => unreachable!(),
        };
        Ok(uses_source && self.marketplace(root)? == Marketplace::Local)
    }

    fn apply(&self, root: &Path, version: &Version, action: PluginAction) -> HostStatus {
        let args: &[&str] = match (self.tool, &action) {
            (Tool::Codex, _) => &["add", PLUGIN_ID, "--json"],
            (Tool::Claude, PluginAction::Install) => {
                &["install", PLUGIN_ID, "--scope", "user", "--json"]
            }
            (Tool::Claude, PluginAction::Update) => {
                &["update", PLUGIN_ID, "--scope", "user", "--json"]
            }
            (Tool::Pi, _) => unreachable!(),
        };
        let _result = self.command(args);
        let mut status = self.inspect(root, version, local_source_version(root).as_ref());
        status.status = match (action, status.status) {
            (PluginAction::Install, Status::UpToDate) => Status::Installed,
            (PluginAction::Install, Status::NotInstalled | Status::Unavailable) => {
                Status::InstallError
            }
            (PluginAction::Install, other) => other,
            (PluginAction::Update, Status::UpToDate) => Status::Updated,
            (PluginAction::Update, _) => Status::Error,
        };
        status
    }
}

fn same_path(value: &Value, expected: &Path) -> bool {
    value
        .as_str()
        .filter(|path| Path::new(path).is_absolute())
        .and_then(|path| fs::canonicalize(path).ok())
        .zip(fs::canonicalize(expected).ok())
        .is_some_and(|(actual, expected)| actual == expected)
}

fn json_file(path: &Path) -> Option<Value> {
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

fn parse_version(version: &str) -> Option<Version> {
    (version.len() <= 64)
        .then(|| Version::parse(version).ok())
        .flatten()
}

fn plugin_version(manifest: &Value) -> Option<Version> {
    if manifest["name"] != "orka" {
        return None;
    }
    parse_version(manifest["version"].as_str()?)
}

fn bundle() -> Result<(ZipArchive<Cursor<&'static [u8]>>, Version)> {
    const ERROR: &str = "The Orka plugin package is unavailable. Reinstall Orka and try again.";
    let mut archive = ZipArchive::new(Cursor::new(BUNDLE)).map_err(|_| ERROR)?;
    let manifest = archive
        .by_name("orka/.codex-plugin/plugin.json")
        .map_err(|_| ERROR)?;
    let manifest = serde_json::from_reader(manifest).map_err(|_| ERROR)?;
    let version = plugin_version(&manifest).ok_or(ERROR)?;
    Ok((archive, version))
}

fn supported_catalog(catalog: &Value) -> bool {
    if catalog["name"] != MARKETPLACE {
        return false;
    }
    let Some(entries) = catalog["plugins"].as_array() else {
        return false;
    };
    let mut matching = entries.iter().filter(|entry| entry["name"] == "orka");
    let Some(entry) = matching.next().and_then(Value::as_object) else {
        return false;
    };
    // Only migrate a plain local Orka entry. Host options such as commands,
    // overrides and command sources belong to their original marketplace.
    matching.next().is_none()
        && entry
            .keys()
            .all(|key| matches!(key.as_str(), "name" | "source" | "description" | "version"))
        && entry.get("source").and_then(Value::as_str) == Some("./plugins/orka")
}

fn local_source_version(root: &Path) -> Option<Version> {
    let plugins = root.join("plugins");
    let source = root.join(PLUGIN_PATH);
    if [root, &plugins, &source]
        .iter()
        .any(|path| !fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir()))
    {
        return None;
    }
    let mut found_catalog = false;
    for catalog in CATALOGS {
        let path = root.join(catalog);
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Ok(_) if json_file(&path).as_ref().is_some_and(supported_catalog) => {
                found_catalog = true;
            }
            _ => return None,
        }
    }
    if !found_catalog {
        return None;
    }
    let codex = plugin_version(&json_file(&source.join(CODEX_MANIFEST))?)?;
    let claude = plugin_version(&json_file(&source.join(CLAUDE_MANIFEST))?)?;
    let standard_bridge = json_file(&source.join(".mcp.json")).is_some_and(|manifest| {
        manifest
            == serde_json::json!({
                "mcpServers": {"orka": {"command": BRIDGE, "args": ["--orka-plugin"]}}
            })
    });
    (standard_bridge && codex == claude).then_some(codex)
}

fn path_missing(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
}

#[cfg(target_os = "macos")]
fn rename_directory(left: &Path, right: &Path, flags: libc::c_uint) -> std::io::Result<()> {
    let left = CString::new(left.as_os_str().as_bytes())?;
    let right = CString::new(right.as_os_str().as_bytes())?;
    if unsafe { libc::renamex_np(left.as_ptr(), right.as_ptr(), flags) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn stage_package(
    root: &Path,
    archive: &mut ZipArchive<Cursor<&[u8]>>,
    version: &Version,
) -> Result<()> {
    const ERROR: &str = "Couldn’t prepare the Orka plugin. Check that the local marketplace is writable and try again.";
    let staged = tempfile::tempdir_in(root).map_err(|_| ERROR)?;
    archive.extract(staged.path()).map_err(|_| ERROR)?;
    if !local_source_version(root).is_some_and(|source| source.cmp_precedence(version).is_le()) {
        return Err("The local Orka marketplace changed. Reopen Connectors and try again.".into());
    }
    // Keep a complete package at the registered path if Orka stops mid-update.
    rename_directory(
        &staged.path().join("orka"),
        &root.join(PLUGIN_PATH),
        libc::RENAME_SWAP,
    )
    .map_err(|_| ERROR)?;
    Ok(())
}

fn lock_marketplace(root: &Path) -> Result<File> {
    if !fs::symlink_metadata(root).is_ok_and(|metadata| metadata.is_dir()) {
        return Err("The local Orka marketplace changed.".into());
    }
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(root.join(".orka-plugin-update.lock"))
        .map_err(|_| "Couldn’t open the Orka plugin manager. Check that the local marketplace is writable and try again.")?;
    FileExt::try_lock_exclusive(&lock)
        .map_err(|_| "An Orka plugin change is already running. Try again in a moment.")?;
    Ok(lock)
}

fn ensure_legacy_catalog(root: &Path) -> Result<()> {
    const ERROR: &str = "Couldn’t create the local Orka marketplace catalog.";
    let catalog = root.join(CATALOGS[0]);
    let directory = catalog.parent().ok_or(ERROR)?;
    if path_missing(directory) {
        match fs::create_dir(directory) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err(ERROR.into()),
        }
    }
    if !fs::symlink_metadata(directory).is_ok_and(|metadata| metadata.is_dir()) {
        return Err(ERROR.into());
    }
    if json_file(&catalog).as_ref().is_some_and(supported_catalog) {
        return Ok(());
    }
    let mut staged = tempfile::NamedTempFile::new_in(directory).map_err(|_| ERROR)?;
    serde_json::to_writer(
        &mut staged,
        &serde_json::json!({
            "name": MARKETPLACE,
            "owner": {"name": "Orka"},
            "plugins": [{"name": "orka", "source": "./plugins/orka"}]
        }),
    )
    .map_err(|_| ERROR)?;
    staged.persist_noclobber(catalog).map_err(|_| ERROR)?;
    Ok(())
}

fn create_marketplace(root: &Path, archive: &mut ZipArchive<Cursor<&[u8]>>) -> Result<()> {
    const ERROR: &str = "Couldn’t prepare the local Orka marketplace.";
    let parent = root.parent().ok_or(ERROR)?;
    fs::create_dir_all(parent).map_err(|_| ERROR)?;
    let staged = tempfile::tempdir_in(parent).map_err(|_| ERROR)?;
    let staged_root = staged.path().join("marketplace");
    let plugins = staged_root.join("plugins");
    fs::create_dir_all(&plugins).map_err(|_| ERROR)?;
    archive.extract(&plugins).map_err(|_| ERROR)?;
    ensure_legacy_catalog(&staged_root)?;
    match rename_directory(&staged_root, root, libc::RENAME_EXCL) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(_) => Err(ERROR.into()),
    }
}

fn install_plugin(root: &Path, assistant: &Assistant) -> Result<HostStatus> {
    let (mut archive, version) = bundle()?;
    let source = local_source_version(root);
    let status = assistant.inspect(root, &version, source.as_ref());
    if status.status != Status::NotInstalled {
        return Ok(status);
    }
    if source.is_none() {
        create_marketplace(root, &mut archive)?;
    }
    let _lock = lock_marketplace(root)?;
    let source = local_source_version(root).ok_or("The local Orka marketplace changed.")?;
    let current = assistant.inspect(root, &version, Some(&source));
    if current.status != Status::NotInstalled {
        return Ok(current);
    }
    if assistant.tool == Tool::Claude {
        ensure_legacy_catalog(root)?;
    }
    let marketplace = match assistant.marketplace(root)? {
        Marketplace::Unregistered => {
            let path = root
                .to_str()
                .ok_or("The local Orka marketplace path is invalid.")?;
            let _result = assistant.command(&["marketplace", "add", path, "--json"]);
            assistant.marketplace(root)?
        }
        registered => registered,
    };
    if marketplace != Marketplace::Local {
        return Ok(HostStatus {
            status: if marketplace == Marketplace::Other {
                Status::MarketplaceConflict
            } else {
                Status::InstallError
            },
            ..current
        });
    }
    if source.cmp_precedence(&version).is_lt() {
        stage_package(root, &mut archive, &version)?;
    }
    Ok(assistant.apply(root, &version, PluginAction::Install))
}

fn check_or_update(
    root: &Path,
    assistants: &[Assistant; 2],
    update: bool,
) -> Result<PluginUpdates> {
    let (mut archive, version) = bundle()?;
    let mut source = local_source_version(root);
    let _lock = if update
        && source
            .as_ref()
            .is_some_and(|source| source.cmp_precedence(&version).is_le())
    {
        let lock = lock_marketplace(root)?;
        source = local_source_version(root);
        Some(lock)
    } else {
        None
    };
    let mut hosts = assistants
        .each_ref()
        .map(|assistant| assistant.inspect(root, &version, source.as_ref()));
    if update
        && hosts
            .iter()
            .any(|host| host.status == Status::UpdateAvailable)
    {
        stage_package(root, &mut archive, &version)?;
        for (assistant, host) in assistants.iter().zip(&mut hosts) {
            if host.status == Status::UpdateAvailable {
                let current =
                    assistant.inspect(root, &version, local_source_version(root).as_ref());
                *host = match current.status {
                    Status::UpdateAvailable => {
                        assistant.apply(root, &version, PluginAction::Update)
                    }
                    Status::UpToDate => HostStatus {
                        status: Status::Updated,
                        ..current
                    },
                    Status::Unavailable => HostStatus {
                        status: Status::Error,
                        ..current
                    },
                    _ => current,
                };
            }
        }
    }
    Ok(PluginUpdates {
        bundled_version: version.to_string(),
        hosts,
    })
}

fn marketplace_root() -> Result<PathBuf> {
    Ok(db::home()?.join(".local/share/orka/plugin-marketplace"))
}

fn plugin_updates(update: bool) -> Result<PluginUpdates> {
    let root = marketplace_root()?;
    let assistants =
        [(Tool::Codex, "codex"), (Tool::Claude, "claude")].map(|(tool, binary)| Assistant {
            tool,
            binary: native::binary(binary).ok(),
        });
    check_or_update(&root, &assistants, update)
}

#[tauri::command]
pub async fn plugin_update_status() -> Result<PluginUpdates> {
    tauri::async_runtime::spawn_blocking(|| plugin_updates(false))
        .await
        .map_err(|_| "Couldn’t check the Orka plugin versions.")?
}

#[tauri::command]
pub async fn update_orka_plugins() -> Result<PluginUpdates> {
    tauri::async_runtime::spawn_blocking(|| plugin_updates(true))
        .await
        .map_err(|_| "Couldn’t update the Orka plugins. Try again.")?
}

#[tauri::command]
pub async fn install_orka_plugin(host: Tool) -> Result<HostStatus> {
    let binary = match host {
        Tool::Codex => "codex",
        Tool::Claude => "claude",
        Tool::Pi => return Err("This assistant does not support plugin installation here.".into()),
    };
    tauri::async_runtime::spawn_blocking(move || {
        let assistant = Assistant {
            tool: host,
            binary: native::binary(binary).ok(),
        };
        install_plugin(&marketplace_root()?, &assistant)
    })
    .await
    .map_err(|_| "Couldn’t install the Orka plugin. Try again.")?
}

#[cfg(test)]
#[path = "plugin_update_tests.rs"]
mod tests;
