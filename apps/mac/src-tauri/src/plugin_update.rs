use crate::{
    db::{self, Result},
    native, profiles,
    session_launcher::{self, Tool},
};
use fs2::FileExt;
use semver::Version;
use serde::Serialize;
use serde_json::Value;
use std::{
    ffi::CString,
    fs::{self, OpenOptions},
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
// Packages up to 0.3.3 baked the app path in. Later ones run libexec/orka-mcp,
// which finds the app wherever it is installed.
const LEGACY_BRIDGE: &str = "/Applications/Orka.app/Contents/MacOS/portable-workspace-mac";
const CLAUDE_BRIDGE: &str = "${CLAUDE_PLUGIN_ROOT}/libexec/orka-mcp";
const CODEX_MCP: &str = "./.codex-plugin/mcp.json";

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
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HostStatus {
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
        let (args, id_key): (&[&str], _) = match self.tool {
            Tool::Codex => (
                &["list", "--marketplace", MARKETPLACE, "--json"],
                "pluginId",
            ),
            Tool::Claude => (&["list", "--json"], "id"),
            Tool::Pi => unreachable!(),
        };
        let Ok(list) = self.command(args) else {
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
                Status::NotInstalled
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

    fn uses_marketplace(&self, entry: &Value, root: &Path) -> Result<bool> {
        let list = self.command(&["marketplace", "list", "--json"])?;
        let source = root.join(PLUGIN_PATH);
        Ok(match self.tool {
            Tool::Codex => {
                entry["source"]["source"] == "local"
                    && same_path(&entry["source"]["path"], &source)
                    && exactly_one_marketplace(list["marketplaces"].as_array(), |market| {
                        market["marketplaceSource"]["sourceType"] == "local"
                            && same_path(&market["marketplaceSource"]["source"], root)
                            && same_path(&market["root"], root)
                    })
            }
            Tool::Claude => {
                same_path(&entry["readFromFolder"], &source)
                    && exactly_one_marketplace(list.as_array(), |market| {
                        market["source"] == "directory"
                            && same_path(&market["path"], root)
                            && same_path(&market["installLocation"], root)
                    })
            }
            Tool::Pi => unreachable!(),
        })
    }

    fn update(&self, root: &Path, version: &Version) -> HostStatus {
        let args: &[&str] = match self.tool {
            Tool::Codex => &["add", PLUGIN_ID, "--json"],
            Tool::Claude => &["update", PLUGIN_ID, "--scope", "user", "--json"],
            Tool::Pi => unreachable!(),
        };
        let _result = self.command(args);
        let mut status = self.inspect(root, version, local_source_version(root).as_ref());
        status.status = if status.status == Status::UpToDate {
            Status::Updated
        } else {
            Status::Error
        };
        status
    }
}

fn exactly_one_marketplace(
    markets: Option<&Vec<Value>>,
    predicate: impl FnOnce(&Value) -> bool,
) -> bool {
    let Some(markets) = markets else { return false };
    let mut matching = markets
        .iter()
        .filter(|market| market["name"] == MARKETPLACE);
    matching.next().is_some_and(predicate) && matching.next().is_none()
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
    let codex_manifest = json_file(&source.join(CODEX_MANIFEST))?;
    let codex = plugin_version(&codex_manifest)?;
    let claude = plugin_version(&json_file(&source.join(CLAUDE_MANIFEST))?)?;
    (standard_bridge(&source, &codex_manifest) && codex == claude).then_some(codex)
}

fn standard_bridge(source: &Path, codex_manifest: &Value) -> bool {
    let server = |command: &str| serde_json::json!({"mcpServers": {"orka": {"command": command, "args": ["--orka-plugin"]}}});
    let Some(claude) = json_file(&source.join(".mcp.json")) else {
        return false;
    };
    if claude == server(LEGACY_BRIDGE) {
        return true;
    }
    let mut codex = server("./libexec/orka-mcp");
    codex["mcpServers"]["orka"]["cwd"] = ".".into();
    codex["mcpServers"]["orka"]["env_vars"] =
        serde_json::json!(["ORKA_PLUGIN_BIN", "ORKA_PROFILE"]);
    claude == server(CLAUDE_BRIDGE)
        && codex_manifest["mcpServers"] == CODEX_MCP
        && json_file(&source.join(CODEX_MCP)) == Some(codex)
}

fn bridge_record(home: &Path, profile: &str) -> PathBuf {
    let state = home.join("Library/Application Support/com.orka.v1");
    if profile == "default" {
        state.join("plugin-bridge")
    } else {
        state.join("profiles").join(profile).join("plugin-bridge")
    }
}

/// Writes the bridge executable path that `libexec/orka-mcp` reads first, so
/// the plugin finds this app wherever it is installed. Best effort, and only
/// for a packaged app the plugin can keep using.
pub fn record_bridge() {
    let executable = crate::updates::executable()
        .ok()
        .filter(|path| path.is_file())
        .or_else(|| std::env::current_exe().ok());
    if let (Ok(home), Some(executable)) = (db::home(), executable) {
        if recordable_bridge(&executable) {
            let _ = write_bridge(&home, profiles::current(), &executable);
        }
    }
}

/// Accepts `Something.app/Contents/MacOS/<bridge>` outside disk images, App
/// Translocation and update leftovers. Dev builds and copies run from a DMG
/// would leave a path that stops working.
fn recordable_bridge(executable: &Path) -> bool {
    let Some(path) = executable.to_str().filter(|_| executable.is_absolute()) else {
        return false;
    };
    let mut parts = executable.iter().rev().skip(1);
    matches!(
        executable.file_name().and_then(|name| name.to_str()),
        Some("portable-workspace-mac" | "orka-desktop")
    ) && parts.next() == Some("MacOS".as_ref())
        && parts.next() == Some("Contents".as_ref())
        && parts
            .next()
            .and_then(|app| app.to_str())
            .is_some_and(|app| app.len() > 4 && app.ends_with(".app"))
        && !path.starts_with("/Volumes/")
        && !path.contains("/AppTranslocation/")
        && !executable
            .iter()
            .any(|part| part == "com.orka.updates" || part == "Previous" || part == "..")
}

fn write_bridge(home: &Path, profile: &str, executable: &Path) -> std::io::Result<()> {
    use std::{io::Write, os::unix::fs::DirBuilderExt};
    let invalid = || std::io::Error::from(std::io::ErrorKind::InvalidInput);
    let line = executable
        .to_str()
        .filter(|path| executable.is_absolute() && !path.contains(['\n', '\r', '\0']))
        .ok_or_else(invalid)?;
    let record = bridge_record(home, profile);
    let parent = record.parent().ok_or_else(invalid)?;
    // Create missing directories below home, refusing any symlink on the way.
    let mut directory = home.to_path_buf();
    for part in parent.strip_prefix(home).map_err(|_| invalid())? {
        directory.push(part);
        match fs::symlink_metadata(&directory) {
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Err(invalid()),
            Err(_) => fs::DirBuilder::new().mode(0o700).create(&directory)?,
        }
    }
    let contents = format!("{line}\n");
    if fs::symlink_metadata(&record).is_ok_and(|metadata| metadata.is_file())
        && fs::read(&record).is_ok_and(|current| current == contents.as_bytes())
    {
        return Ok(());
    }
    // NamedTempFile is created 0600 with O_EXCL; rename replaces a symlink
    // at the target instead of following it.
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(contents.as_bytes())?;
    file.persist(&record).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn swap_directories(left: &Path, right: &Path) -> std::io::Result<()> {
    let left = CString::new(left.as_os_str().as_bytes())?;
    let right = CString::new(right.as_os_str().as_bytes())?;
    // Swap the directories on the same filesystem to keep a complete package
    // at the path used by both assistants if Orka stops during the update.
    if unsafe { libc::renamex_np(left.as_ptr(), right.as_ptr(), libc::RENAME_SWAP) } != 0 {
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
    swap_directories(&staged.path().join("orka"), &root.join(PLUGIN_PATH)).map_err(|_| ERROR)?;
    Ok(())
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
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(root.join(".orka-plugin-update.lock"))
            .map_err(|_| "Couldn’t open the Orka plugin updater. Check that the local marketplace is writable and try again.")?;
        FileExt::try_lock_exclusive(&lock)
            .map_err(|_| "An Orka plugin update is already running. Try again in a moment.")?;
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
                    Status::UpdateAvailable => assistant.update(root, &version),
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

fn plugin_updates(update: bool) -> Result<PluginUpdates> {
    let root = db::home()?.join(".local/share/orka/plugin-marketplace");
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

#[cfg(test)]
#[path = "plugin_update_tests.rs"]
mod tests;
