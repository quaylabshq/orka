//! Exact script versions and approval markers shared by thencee and Orka.

use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

pub type Manifest<'a> = BTreeMap<&'a str, (&'a str, bool)>;

pub fn manifest<'a>(files: impl IntoIterator<Item = (&'a str, &'a str, bool)>) -> Manifest<'a> {
    files
        .into_iter()
        .filter(|(path, _, executable)| script(path, *executable))
        .map(|(path, hash, executable)| (path, (hash, executable)))
        .collect()
}

/// Only known documentation and assets outside script folders can be installed
/// without approval. An interpreter can run a script without an executable bit.
fn script(path: &str, executable: bool) -> bool {
    executable
        || path
            .split('/')
            .any(|part| part.eq_ignore_ascii_case("scripts") || part.eq_ignore_ascii_case("bin"))
        || !Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "md" | "markdown"
                        | "txt"
                        | "rst"
                        | "png"
                        | "jpg"
                        | "jpeg"
                        | "gif"
                        | "webp"
                        | "pdf"
                        | "csv"
                        | "json"
                        | "yaml"
                        | "yml"
                        | "toml"
                )
            })
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn fingerprint(manifest: &Manifest<'_>) -> String {
    digest(json!(manifest).to_string().as_bytes())
}

pub fn marker(home: &Path, scope: [&str; 4], fingerprint: &str, state: &str) -> PathBuf {
    let [server, account, project, resource] = scope;
    let name = digest(
        json!([server, account, project, resource, fingerprint, state])
            .to_string()
            .as_bytes(),
    );
    home.join(".thencee/skill-approvals").join(name)
}

pub fn approved(marker: &Path) -> bool {
    if !marker
        .ancestors()
        .skip(1)
        .take(2)
        .all(|path| fs::symlink_metadata(path).is_ok_and(|info| info.is_dir()))
        || !fs::symlink_metadata(marker).is_ok_and(|info| info.is_file() && info.len() == 3)
    {
        return false;
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let Ok(file) = options.open(marker) else {
        return false;
    };
    let mut marker = Vec::new();
    file.take(4).read_to_end(&mut marker).is_ok() && marker == b"yes"
}

/// Read a service skill manifest. A malformed script row never counts as an
/// approved one. Callers validate the manifest before installing its files.
pub fn resource_manifest(resource: &serde_json::Value) -> Manifest<'_> {
    manifest(
        resource["files"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|file| {
                (
                    file["path"].as_str().unwrap_or_default(),
                    file["hash"].as_str().unwrap_or_default(),
                    file["executable"] == true,
                )
            }),
    )
}
