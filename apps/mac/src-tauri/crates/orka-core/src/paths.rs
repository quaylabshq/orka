//! Portable path checks used before either host installs synced files.

use std::{
    fmt,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, PartialEq, Eq)]
pub enum RelativePathError {
    Unsafe,
    InvalidEncoding,
    WindowsName(String),
}

impl fmt::Display for RelativePathError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(match self {
            Self::Unsafe => "Unsafe relative path",
            Self::InvalidEncoding => "Unsupported file name encoding",
            Self::WindowsName(_) => "Unsupported Windows file name",
        })
    }
}

impl std::error::Error for RelativePathError {}

pub fn is_env_path(raw: &str) -> bool {
    raw.split(['/', '\\']).any(|part| {
        let name = part.to_ascii_lowercase();
        name == ".env" || name.starts_with(".env.") || name.ends_with(".env")
    })
}

pub fn safe_relative(raw: &str) -> Result<PathBuf, RelativePathError> {
    let path = Path::new(raw);
    if raw.is_empty()
        || raw.contains('\\')
        || raw.chars().any(char::is_control)
        || path.is_absolute()
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(RelativePathError::Unsafe);
    }
    #[cfg(windows)]
    validate_windows_name(raw)?;
    Ok(path.into())
}

pub fn portable_relative(path: &Path) -> Result<String, RelativePathError> {
    let mut names = Vec::new();
    for component in path.components() {
        let Component::Normal(name) = component else {
            return Err(RelativePathError::Unsafe);
        };
        names.push(name.to_str().ok_or(RelativePathError::InvalidEncoding)?);
    }
    let relative = names.join("/");
    safe_relative(&relative)?;
    Ok(relative)
}

pub fn validate_windows_name(relative: &str) -> Result<(), RelativePathError> {
    for part in relative.split('/') {
        let stem = part
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end_matches(' ');
        let stem = stem.to_ascii_uppercase();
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
            return Err(RelativePathError::WindowsName(relative.to_owned()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_paths_preserve_names_and_reject_hidden_escapes() {
        assert_eq!(
            portable_relative(&Path::new("docs").join("Release notes.md")).unwrap(),
            "docs/Release notes.md"
        );
        for path in ["", "../skill", "/tmp/skill", "skill\\file", "skill/../file"] {
            assert_eq!(safe_relative(path), Err(RelativePathError::Unsafe));
        }
        for path in ["AUX.md", "dir/COM¹.log", "dir/name."] {
            assert!(matches!(
                validate_windows_name(path),
                Err(RelativePathError::WindowsName(_))
            ));
        }
    }
}
