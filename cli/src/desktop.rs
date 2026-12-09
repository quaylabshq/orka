//! Detects Orka for Mac, the desktop app, without touching its locks or files.
//! When it's installed it owns sync on this machine, so thencee doesn't write
//! into folders.

use crate::error::{Error, Result};
use crate::paths;
use std::path::{Path, PathBuf};

/// The first sign of an installed desktop app, if any.
pub fn installed() -> Option<PathBuf> {
    let (system, home, data, local_app_data) = match paths::test_home() {
        Some(test) => (
            test.join("system"),
            test.clone(),
            Some(test.join("data")),
            Some(test.join("data")),
        ),
        None => (
            PathBuf::from("/"),
            paths::home().ok()?,
            dirs::data_local_dir(),
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
        ),
    };
    candidates(&system, &home, data.as_deref(), local_app_data.as_deref())
        .into_iter()
        .find(|path| path.exists())
}

/// Where the desktop app leaves a trace on this platform.
fn candidates(
    system: &Path,
    home: &Path,
    data: Option<&Path>,
    local_app_data: Option<&Path>,
) -> Vec<PathBuf> {
    let mut found = Vec::new();
    if cfg!(target_os = "macos") {
        found.push(system.join("Applications/Orka.app"));
        found.push(home.join("Applications/Orka.app"));
    }
    if cfg!(target_os = "linux") {
        // The Debian package installs the app's `mainBinaryName`.
        found.push(system.join("usr/bin/orka"));
    }
    if cfg!(windows) {
        // The NSIS installer runs per user and installs into %LOCALAPPDATA%\<productName>.
        found.extend(local_app_data.map(|path| path.join("Orka").join("uninstall.exe")));
    }
    // The app's data root, from `db::base_root`.
    found.extend(data.map(|path| path.join("com.orka.v1")));
    found
}

pub const OWNS_SYNC: &str = "Orka for Mac is installed on this machine, so it keeps this checkout in sync. Connect the folder in the app instead; thencee won't write into folders here.";

/// Refuses commands that write into folders when the desktop app is installed.
pub fn refuse_writes() -> Result<()> {
    match installed() {
        Some(_) => Err(Error::desktop(OWNS_SYNC)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_root_counts_on_every_platform() {
        let found = candidates(
            Path::new("/"),
            Path::new("/home/me"),
            Some(Path::new("/data")),
            None,
        );
        assert!(found.contains(&PathBuf::from("/data/com.orka.v1")));
        if cfg!(target_os = "macos") {
            assert!(found.contains(&PathBuf::from("/Applications/Orka.app")));
            assert!(found.contains(&PathBuf::from("/home/me/Applications/Orka.app")));
        }
        if cfg!(target_os = "linux") {
            assert!(found.contains(&PathBuf::from("/usr/bin/orka")));
        }
    }
}
