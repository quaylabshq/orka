use crate::error::{Error, Result};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Debug builds can run against a throwaway home folder, so tests never read or
/// write the real one or its keychain. Mirrors `db::home` and `ORKA_TEST_HOME`.
pub fn test_home() -> Option<PathBuf> {
    // Unit tests honour it in release builds too.
    #[cfg(any(debug_assertions, test))]
    if let Some(path) = std::env::var_os("THENCEE_TEST_HOME") {
        return Some(path.into());
    }
    None
}

pub fn home() -> Result<PathBuf> {
    test_home()
        .or_else(dirs::home_dir)
        .ok_or_else(|| Error::failed("Can't find your home folder."))
}

/// `~/.thencee`, which holds the sign-in metadata and links.
pub fn state_root() -> Result<PathBuf> {
    Ok(home()?.join(".thencee"))
}

/// Creates a folder only its owner can open (0700 on Unix), along with any
/// folders between it and `~/.thencee`.
pub fn private_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(|error| write_error(path, &error))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let root = state_root().ok().filter(|root| path.starts_with(root));
        for folder in path.ancestors() {
            fs::set_permissions(folder, fs::Permissions::from_mode(0o700))
                .map_err(|error| write_error(folder, &error))?;
            if root.as_deref().is_none_or(|root| folder == root) {
                break;
            }
        }
    }
    Ok(())
}

/// Replaces a file atomically with owner-only permissions (0600 on Unix). On
/// Windows the file inherits the user profile's private access list.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().ok_or("Missing parent folder")?;
    private_dir(parent)?;
    let mut staged =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| write_error(path, &error))?;
    io::Write::write_all(&mut staged, bytes).map_err(|error| write_error(path, &error))?;
    staged
        .as_file()
        .sync_all()
        .map_err(|error| write_error(path, &error))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(staged.path(), fs::Permissions::from_mode(0o600))
            .map_err(|error| write_error(path, &error))?;
    }
    staged
        .persist(path)
        .map_err(|error| write_error(path, &error.error))?;
    Ok(())
}

pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(Error::failed(format!(
                "Can't read {}: {error}",
                display(path)
            )))
        }
    };
    serde_json::from_slice(&bytes).map(Some).map_err(|_| {
        Error::failed(format!(
            "{} is damaged. Move it aside and try again.",
            display(path)
        ))
    })
}

pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    bytes.push(b'\n');
    write_private(path, &bytes)
}

pub fn remove_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(Error::failed(format!(
            "Can't remove {}: {error}",
            display(path)
        ))),
    }
}

/// `fs::canonicalize` without Windows' `\\?\` prefix on ordinary drive paths,
/// so Git, Claude Code's folder names and messages see the usual form.
pub fn canonical(path: &Path) -> io::Result<PathBuf> {
    let path = fs::canonicalize(path)?;
    if cfg!(windows) {
        if let Some(plain) = path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
            if plain.as_bytes().get(1) == Some(&b':') && plain.len() < 260 {
                return Ok(PathBuf::from(plain));
            }
        }
    }
    Ok(path)
}

/// A path for messages, without the `\\?\` prefix Windows adds to canonical
/// paths. On Windows its separators are all Windows' own, though thencee
/// joins paths such as `.thencee/checkout-id` to a folder as they are.
pub fn display(path: &Path) -> String {
    let text = path.display().to_string();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    if cfg!(windows) {
        text.replace('/', r"\")
    } else {
        text.to_owned()
    }
}

fn write_error(path: &Path, error: &io::Error) -> Error {
    Error::failed(format!("Can't write {}: {}", display(path), said(error)))
}

/// What `error` says, for a message. tempfile's own errors end with
/// " at path " and the temporary file's path, which means nothing to you,
/// on every platform, so that part goes and the OS's words stay.
pub fn said(error: &io::Error) -> String {
    let text = error.to_string();
    match (error.get_ref(), text.split_once(" at path ")) {
        (Some(_), Some((said, _))) => said.to_owned(),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn private_files_are_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(".thencee");
        let file = folder.join("credentials.json");
        write_private(&file, b"{}").unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&folder), 0o700);
        assert_eq!(mode(&file), 0o600);

        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        write_private(&file, b"{\"changed\":true}").unwrap();
        assert_eq!(mode(&folder), 0o700);
        assert_eq!(mode(&file), 0o600);
        assert_eq!(fs::read(&file).unwrap(), b"{\"changed\":true}");
    }

    /// tempfile's errors name its temporary file; a message names the file
    /// being written and keeps only what the OS said.
    #[test]
    fn messages_keep_only_what_the_os_said() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("config.json");
        let error = tempfile::NamedTempFile::new_in(home.path().join("missing")).unwrap_err();
        assert!(error.to_string().contains(" at path "), "{error}");
        // A folder that isn't there: ENOENT, or on Windows ERROR_PATH_NOT_FOUND.
        let os = io::Error::from_raw_os_error(if cfg!(windows) { 3 } else { 2 });
        let expected = format!("Can't write {}: {os}", display(&path));
        assert_eq!(write_error(&path, &error).message, expected);
        assert_eq!(write_error(&path, &os).message, expected);
    }

    /// thencee joins paths such as `.thencee/checkout-id` to a folder as
    /// they are, so on Windows a message shows Windows' separator in their
    /// place. Elsewhere a backslash belongs to a file's name, and stays.
    #[test]
    fn messages_show_the_systems_separators() {
        let path = Path::new("app").join(".thencee/checkout-id");
        let parts = Path::new("app").join(".thencee").join("checkout-id");
        assert_eq!(display(&path), parts.display().to_string());
        #[cfg(unix)]
        assert_eq!(display(Path::new(r"app/a\b")), r"app/a\b");
    }

    #[test]
    fn damaged_json_names_the_file() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("links.json");
        fs::write(&file, "{").unwrap();
        let error = read_json::<serde_json::Value>(&file).unwrap_err();
        assert!(error.message.contains("links.json is damaged"));
        assert!(
            read_json::<serde_json::Value>(&home.path().join("missing.json"))
                .unwrap()
                .is_none()
        );
    }
}
