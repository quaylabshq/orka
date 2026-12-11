//! Exact script versions and approval markers shared by thencee and Orka.

use orka_core::digest;
use serde_json::json;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_to_the_shared_crate_preserves_existing_approval_markers() {
        let scope = [
            "https://orka.example.test",
            "account",
            "project",
            "resource",
        ];
        let home = Path::new("home");
        let before = manifest([
            ("SKILL.md", "old-prose", false),
            ("scripts/run.py", "old-digest", false),
        ]);
        let after = manifest([
            ("SKILL.md", "new-prose", false),
            ("scripts/run.py", "old-digest", false),
        ]);
        let stored = home
            .join(".thencee/skill-approvals")
            .join("6b6fa8bd3777680181a9984c7a618af8e66e335d2068592487c59eb06546a2b4");
        for scripts in [&before, &after] {
            assert_eq!(
                marker(home, scope, &fingerprint(scripts), "approved"),
                stored
            );
        }
        let changed = manifest([("scripts/run.py", "new-digest", false)]);
        assert_ne!(
            marker(home, scope, &fingerprint(&changed), "approved"),
            stored
        );
    }
}
