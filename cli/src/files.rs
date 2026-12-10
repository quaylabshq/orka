//! Path safety and file capture, mirrored from the desktop's `packages.rs` and
//! `db.rs` so the CLI accepts and writes exactly what the app does.

use crate::error::{Error, Result};
use crate::paths::display;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Component, Path, PathBuf},
};

/// Mirrors `db::digest`: lowercase SHA-256 hex.
pub fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Mirrors `packages::is_env_path`.
pub fn is_env_path(raw: &str) -> bool {
    raw.split(['/', '\\']).any(|part| {
        let name = part.to_ascii_lowercase();
        name == ".env" || name.starts_with(".env.") || name.ends_with(".env")
    })
}

pub const ENV_FILE_ERROR: &str =
    "Secret files cannot be included in shared content. Local files are preserved.";

/// Mirrors `packages::safe_relative`: no empty, absolute, `..` or backslash paths.
pub fn safe_relative(raw: &str) -> Result<PathBuf> {
    let path = Path::new(raw);
    if raw.is_empty()
        || raw.contains('\\')
        || raw.chars().any(char::is_control)
        || path.is_absolute()
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(Error::failed(format!("Unsafe relative path: {raw:?}")));
    }
    #[cfg(windows)]
    validate_windows_name(raw)?;
    Ok(path.into())
}

/// Mirrors `packages::portable_relative`: forward slashes on every platform.
pub fn portable_relative(path: &Path) -> Result<String> {
    let mut names = Vec::new();
    for part in path.components() {
        let Component::Normal(name) = part else {
            return Err(Error::failed("Unsafe relative path"));
        };
        names.push(name.to_str().ok_or("Unsupported file name encoding")?);
    }
    let relative = names.join("/");
    safe_relative(&relative)?;
    Ok(relative)
}

/// Mirrors `windows_platform::validate_relative_path`.
pub fn validate_windows_name(relative: &str) -> Result<()> {
    for part in relative.split('/') {
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end_matches(' ')
            .to_ascii_uppercase();
        let numbered_device = stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|suffix| {
                matches!(
                    suffix,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            });
        if part.is_empty()
            || part.ends_with(['.', ' '])
            || part.chars().any(|ch| {
                ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*')
            })
            || matches!(
                stem.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            )
            || numbered_device
        {
            return Err(Error::failed(format!(
                "Unsupported Windows file name: {relative:?}"
            )));
        }
    }
    Ok(())
}

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    metadata.file_type().is_symlink()
}

/// Mirrors `packages::check_existing_directory`: every folder from `base` to
/// `target` exists and none is a symlink or a file.
pub fn check_existing_directory(base: &Path, target: &Path) -> Result<()> {
    walk_directories(base, target, false)
}

/// Mirrors `packages::safe_directory`: like `check_existing_directory`, but
/// creates missing folders one at a time.
pub fn safe_directory(base: &Path, target: &Path) -> Result<()> {
    walk_directories(base, target, true)
}

fn walk_directories(base: &Path, target: &Path, create: bool) -> Result<()> {
    if fs::symlink_metadata(base).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        return Err(Error::failed(format!("{} is a symlink", display(base))));
    }
    let relative = target
        .strip_prefix(base)
        .map_err(|_| Error::failed(format!("{} is outside the checkout", display(target))))?;
    let mut current = base.to_path_buf();
    for part in relative.components() {
        if !matches!(part, Component::Normal(_)) {
            return Err(Error::failed("Unsafe folder path"));
        }
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if is_link(&metadata) || !metadata.is_dir() => {
                return Err(Error::failed(format!(
                    "{} is a symlink or a file, so thencee left it alone",
                    display(&current)
                )))
            }
            Ok(_) => {}
            Err(error) if create && error.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|error| {
                    Error::failed(format!("Can't create {}: {error}", display(&current)))
                })?
            }
            Err(error) => {
                return Err(Error::failed(format!(
                    "Can't open {}: {error}",
                    display(&current)
                )))
            }
        }
    }
    Ok(())
}

/// Mirrors `db::atomic`: write a sibling temporary file, then rename it over the target.
/// Unlike the app, it keeps the mode of a file that is there, and gives a new
/// one 0644 less what the umask takes away, as Git's template gives its
/// exclude file.
pub fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    write(path, bytes, true).map(|_| ())
}

/// Like `atomic`, but never replaces anything at `path`, even something that
/// appears while it writes: `false` says something was there.
pub fn create(path: &Path, bytes: &[u8]) -> Result<bool> {
    write(path, bytes, false)
}

/// Renames `staged` to `path` only if nothing is there. Debug builds fail
/// with the OS error that `THENCEE_TEST_CREATE_ERROR` names, as a file
/// system without that rename would, since tests can't mount one.
fn persist_new(staged: tempfile::NamedTempFile, path: &Path) -> io::Result<()> {
    // Unit tests honour it in release builds too.
    #[cfg(any(debug_assertions, test))]
    if let Some(code) = std::env::var("THENCEE_TEST_CREATE_ERROR")
        .ok()
        .and_then(|code| code.parse().ok())
    {
        return Err(io::Error::from_raw_os_error(code));
    }
    staged
        .persist_noclobber(path)
        .map(drop)
        .map_err(|error| error.error)
}

fn write(path: &Path, bytes: &[u8], replace: bool) -> Result<bool> {
    let parent = path.parent().ok_or("Missing parent folder")?;
    let failed =
        |error: io::Error| Error::failed(format!("Can't write {}: {error}", display(path)));
    if replace && fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
    {
        return Err(Error::failed(format!(
            "{} is a symlink, so thencee left it alone",
            display(path)
        )));
    }
    // The umask applies to the mode a file is created with.
    #[cfg(unix)]
    let created = tempfile::Builder::new()
        .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o644))
        .tempfile_in(parent);
    #[cfg(not(unix))]
    let created = tempfile::NamedTempFile::new_in(parent);
    let mut staged = created.map_err(failed)?;
    // A file that is there, such as Git's exclude file in a folder shared
    // with a group, keeps its mode, which the umask may not allow.
    #[cfg(unix)]
    if let Ok(metadata) = fs::metadata(path) {
        staged
            .as_file()
            .set_permissions(metadata.permissions())
            .map_err(failed)?;
    }
    io::Write::write_all(&mut staged, bytes).map_err(failed)?;
    staged.as_file().sync_all().map_err(failed)?;
    if replace {
        staged.persist(path).map_err(|error| failed(error.error))?;
    } else if let Err(error) = persist_new(staged, path) {
        return match error.kind() {
            io::ErrorKind::AlreadyExists => Ok(false),
            // Writing in place instead could leave part of a file there.
            io::ErrorKind::Unsupported => Err(Error::failed(format!(
                "Can't write {}: its file system can't add a file without the risk of replacing one, as with exFAT and FAT drives on macOS ({error}).",
                display(path)
            ))),
            _ => Err(failed(error)),
        };
    }
    #[cfg(unix)]
    fs::File::open(parent)
        .and_then(|folder| folder.sync_all())
        .map_err(failed)?;
    Ok(true)
}

/// Mirrors `packages::write_file`: safe parent folders, atomic bytes, and the
/// package's executable bit on Unix.
pub fn write_file(base: &Path, path: &Path, bytes: &[u8], executable: bool) -> Result<()> {
    safe_directory(base, path.parent().ok_or("Missing parent folder")?)?;
    atomic(path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if executable { 0o755 } else { 0o644 };
        fs::set_permissions(path, fs::Permissions::from_mode(mode))
            .map_err(|error| Error::failed(format!("Can't write {}: {error}", display(path))))?;
    }
    #[cfg(not(unix))]
    let _ = executable;
    Ok(())
}

/// A file read from disk with its manifest entry `{path, hash, size, executable}`.
#[derive(Clone, Debug)]
pub struct Captured {
    pub entry: Value,
    pub bytes: Vec<u8>,
}

/// Mirrors `packages::capture_file`.
pub fn capture_file(path: &Path, name: &str) -> Result<Captured> {
    if is_env_path(name) {
        return Err(Error::failed(ENV_FILE_ERROR));
    }
    let read = |error: io::Error| Error::failed(format!("Can't read {}: {error}", display(path)));
    if fs::symlink_metadata(path)
        .map_err(read)?
        .file_type()
        .is_symlink()
    {
        return Err(Error::failed("Symlinked files are excluded"));
    }
    let bytes = fs::read(path).map_err(read)?;
    #[cfg(unix)]
    let executable = {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).map_err(read)?.permissions().mode() & 0o111 != 0
    };
    #[cfg(not(unix))]
    let executable = false;
    Ok(Captured {
        entry: json!({"path":name,"hash":digest(&bytes),"size":bytes.len(),"executable":executable}),
        bytes,
    })
}

/// Mirrors `packages::directory`: every file in a skill folder, sorted by path,
/// within the service's size limits and with no symlinks or ENV files.
pub fn directory(path: &Path) -> Result<Vec<Captured>> {
    if fs::symlink_metadata(path)
        .map_err(|error| Error::failed(format!("Can't read {}: {error}", display(path))))?
        .file_type()
        .is_symlink()
    {
        return Err(Error::failed("Symlinked packages are excluded"));
    }
    let mut files = Vec::new();
    let mut total = 0;
    for (relative, file) in walk_files(path)? {
        if is_env_path(&relative) {
            return Err(Error::failed(ENV_FILE_ERROR));
        }
        let captured = capture_file(&file, &relative)?;
        let size = captured.bytes.len() as u64;
        total += size;
        if files.len() >= 200 || total > 4_000_000 || size > 1_000_000 {
            return Err(Error::failed("Skill exceeds size limits"));
        }
        files.push(captured);
    }
    files.sort_by(|a, b| a.entry["path"].as_str().cmp(&b.entry["path"].as_str()));
    if !files.iter().any(|file| file.entry["path"] == "SKILL.md") {
        return Err(Error::failed("Skill is missing SKILL.md"));
    }
    Ok(files)
}

/// The hash of every file below `root`, keyed by portable relative path. A
/// symlink anywhere below it is an error, so callers never follow one.
pub fn folder_hashes(root: &Path) -> Result<BTreeMap<String, String>> {
    walk_files(root)?
        .into_iter()
        .map(|(relative, path)| {
            let bytes = fs::read(&path).map_err(|error| {
                Error::failed(format!("Can't read {}: {error}", display(&path)))
            })?;
            Ok((relative, digest(&bytes)))
        })
        .collect()
}

/// Every file below `root`, by portable relative path, with its path. A
/// symlink anywhere below it is an error.
pub fn walk_files(root: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(folder) = pending.pop() {
        let entries = fs::read_dir(&folder)
            .map_err(|error| Error::failed(format!("Can't read {}: {error}", display(&folder))))?;
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path).map_err(|error| {
                Error::failed(format!("Can't read {}: {error}", display(&path)))
            })?;
            if is_link(&metadata) {
                return Err(Error::failed("Package contains symlink"));
            }
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() {
                let relative = path.strip_prefix(root).map_err(|error| error.to_string())?;
                found.push((portable_relative(relative)?, path));
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_paths_must_stay_inside() {
        for unsafe_path in [
            "",
            "/etc/passwd",
            "../outside",
            "a/../../b",
            "./a",
            "a\\b",
            "a\nb",
        ] {
            assert!(safe_relative(unsafe_path).is_err(), "{unsafe_path:?}");
        }
        assert_eq!(
            safe_relative("notes/plan.md").unwrap(),
            Path::new("notes/plan.md")
        );
        assert_eq!(
            portable_relative(&Path::new("a").join("b").join("c.md")).unwrap(),
            "a/b/c.md"
        );
    }

    #[test]
    fn windows_names_follow_the_app() {
        for name in [
            "CON", "aux.txt", "COM1", "lpt²", "name.", "name ", "a:b", "x*y",
        ] {
            assert!(validate_windows_name(name).is_err(), "{name}");
        }
        assert!(validate_windows_name("COM10/notes.md").is_ok());
    }

    #[test]
    fn env_files_are_recognized() {
        for path in [".env", "config/.env.local", "prod.env", "A/.ENV"] {
            assert!(is_env_path(path), "{path}");
        }
        assert!(!is_env_path("environment.md"));
    }

    #[cfg(unix)]
    #[test]
    fn folders_refuse_symlinks_on_the_way() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), root.path().join("link")).unwrap();
        let error = safe_directory(root.path(), &root.path().join("link/inner")).unwrap_err();
        assert!(error.message.contains("symlink"));
        assert!(!outside.path().join("inner").exists());

        fs::write(root.path().join("file"), "").unwrap();
        assert!(safe_directory(root.path(), &root.path().join("file/inner")).is_err());

        safe_directory(root.path(), &root.path().join("new/deeper")).unwrap();
        assert!(root.path().join("new/deeper").is_dir());
        assert!(check_existing_directory(root.path(), &root.path().join("missing")).is_err());
        assert!(safe_directory(root.path(), Path::new("/elsewhere")).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn writes_replace_files_but_not_symlinks() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("dir/run.sh");
        write_file(root.path(), &target, b"echo hi", true).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"echo hi");
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o755
        );
        let secret = root.path().join("secret");
        fs::write(&secret, "keep").unwrap();
        let link = root.path().join("dir/link.md");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        assert!(write_file(root.path(), &link, b"overwrite", false).is_err());
        assert_eq!(fs::read(&secret).unwrap(), b"keep");
    }

    #[test]
    fn skill_folders_match_the_app_manifest() {
        let root = tempfile::tempdir().unwrap();
        let skill = root.path().join("review");
        fs::create_dir_all(skill.join("scripts")).unwrap();
        fs::write(skill.join("SKILL.md"), "# Review\n").unwrap();
        fs::write(skill.join("scripts/check.sh"), "exit 0\n").unwrap();
        let files = directory(&skill).unwrap();
        let entries: Vec<_> = files.iter().map(|file| file.entry.clone()).collect();
        assert_eq!(
            Value::Array(entries),
            json!([
                {"path":"SKILL.md","hash":digest(b"# Review\n"),"size":9,"executable":false},
                {"path":"scripts/check.sh","hash":digest(b"exit 0\n"),"size":7,"executable":false},
            ])
        );
        fs::write(skill.join(".env"), "TOKEN=1").unwrap();
        assert_eq!(directory(&skill).unwrap_err().message, ENV_FILE_ERROR);
        fs::remove_file(skill.join(".env")).unwrap();
        fs::remove_file(skill.join("SKILL.md")).unwrap();
        assert_eq!(
            directory(&skill).unwrap_err().message,
            "Skill is missing SKILL.md"
        );
    }

    #[test]
    fn digest_is_lowercase_sha256() {
        assert_eq!(
            digest(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
