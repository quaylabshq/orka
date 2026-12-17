//! Only the local owner can preview a finalized citation. Sharing recomputes
//! that exact selection from disk instead of trusting a renderer's file body.
use super::*;
use crate::{packages, session_redaction::SessionRedactor};
use std::{
    fs::OpenOptions,
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
};

const LIMIT: u64 = 512 * 1024;
const PRIVATE: &str = "Source unavailable. Choose a small, non-sensitive project text file.";
const DIFF: &str = "No reviewable changes against the current commit.";

fn safe_text(reader: impl Read) -> Result<String> {
    let mut content = String::new();
    reader
        .take(LIMIT + 1)
        .read_to_string(&mut content)
        .map_err(|_| PRIVATE)?;
    if content.len() > LIMIT as usize
        || content.contains('\0')
        || transcript::redact(&content) != content
    {
        return Err(PRIVATE.into());
    }
    SessionRedactor::check_upload(content.as_bytes())?;
    Ok(content)
}

fn read(root: &Path, path: &str) -> Result<String> {
    let relative = packages::safe_relative(path)?;
    if path.contains([':', '\\'])
        || path.split('/').any(|part| {
            let lower = part.to_ascii_lowercase();
            lower.starts_with('.')
                || [
                    "credential",
                    "secret",
                    "password",
                    "id_rsa",
                    "id_ed25519",
                    ".pem",
                    ".key",
                    ".p12",
                ]
                .iter()
                .any(|word| lower.contains(word))
        })
    {
        return Err(PRIVATE.into());
    }
    let full = root.join(relative);
    packages::check_existing_directory(root, full.parent().ok_or(PRIVATE)?)?;
    if !full
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= LIMIT)
        || full.canonicalize().map_err(|_| PRIVATE)? != full
    {
        return Err(PRIVATE.into());
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        #[cfg(target_os = "macos")]
        let flags = libc::O_NOFOLLOW_ANY;
        #[cfg(not(target_os = "macos"))]
        let flags = libc::O_NOFOLLOW;
        options.custom_flags(flags | libc::O_NONBLOCK);
    }
    let file = options.open(&full).map_err(|_| PRIVATE)?;
    let meta = file.metadata().map_err(|_| PRIVATE)?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err(PRIVATE.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink() != 1 {
            return Err(PRIVATE.into());
        }
    }
    safe_text(file)
}

// Read a blob directly so repository clean filters, textconv and external
// diff programs never process an agent-supplied path.
fn diff(root: &Path, path: &str, content: &str) -> Result<String> {
    let mut git = Command::new("/usr/bin/git");
    git.current_dir(root)
        .env_clear()
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_NO_LAZY_FETCH", "1")
        .args(["--no-pager", "--no-replace-objects", "cat-file", "blob"])
        .arg(format!("HEAD:./{path}"))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    let mut child = git.spawn().map_err(|_| DIFF)?;
    let base = safe_text(child.stdout.take().ok_or(DIFF)?);
    if base.is_err() {
        let _ = child.kill();
    }
    if !child.wait().is_ok_and(|s| s.success()) {
        return Err(DIFF.into());
    }
    let base = base?;
    let scratch = tempfile::tempdir().map_err(|_| DIFF)?;
    for (file, data) in [("committed", base.as_str()), ("working", content)] {
        let mut f = std::fs::File::create(scratch.path().join(file)).map_err(|_| DIFF)?;
        f.write_all(data.as_bytes()).map_err(|_| DIFF)?;
    }
    let result = Command::new("/usr/bin/git")
        .current_dir(scratch.path())
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .args([
            "--no-pager",
            "diff",
            "--no-index",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--",
            "committed",
            "working",
        ])
        .output()
        .map_err(|_| DIFF)?;
    if result.status.code() != Some(1) {
        return Err(DIFF.into());
    }
    let output = safe_text(result.stdout.as_slice())?;
    let start = output.find("@@ ").ok_or(DIFF)?;
    Ok(output[start..].to_owned())
}

pub(super) fn preview(host: &Host, input: &Value) -> Result<Value> {
    let (_, project) = host.checked()?;
    if sources::paused_upload_sources(&project).contains(&host.source["sourceId"]) {
        return Err("Uploads for this folder are paused.".into());
    }
    let path = field(input, "path")?;
    let position = input["position"].as_u64().ok_or(PRIVATE)? as usize;
    let kind = field(input, "kind")?;
    let line = input["line"]
        .as_u64()
        .filter(|n| (1..=LIMIT).contains(n))
        .ok_or(PRIVATE)? as usize;
    {
        let state = host.lock()?;
        if state.ending
            || state.room.as_deref() != Some(field(input, "roomId")?)
            || !state.preview(&host.title)?["messages"][position]["files"]
                .as_array()
                .is_some_and(|files| files.iter().any(|f| f == path))
        {
            return Err(PRIVATE.into());
        }
    }
    let root = Path::new(field(&host.source, "path")?)
        .canonicalize()
        .map_err(|_| PRIVATE)?;
    let content = read(&root, path)?;
    let text = match kind {
        "excerpt" => content
            .lines()
            .skip(line - 1)
            .take(24)
            .collect::<Vec<_>>()
            .join("\n"),
        "diff" if line == 1 => diff(&root, path, &content)?,
        _ => return Err(PRIVATE.into()),
    };
    if text.is_empty() || text.len() > 16 * 1024 {
        return Err("Choose a smaller selection of source lines.".into());
    }
    SessionRedactor::check_upload(text.as_bytes())?;
    let revision = db::digest(content.as_bytes());
    let mut result = json!({"path":path,"revision":revision,"line":line,"kind":kind,"text":text,"position":position});
    result["review"] = json!(db::digest(
        json!([input["roomId"], result]).to_string().as_bytes()
    ));
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn references_are_bounded_to_visible_regular_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        for path in ["readme", ".env", "credentials.json"] {
            std::fs::write(root.join(path), "first line\n").unwrap();
        }
        assert_eq!(read(&root, "readme").unwrap(), "first line\n");
        for path in ["../readme", ".env", "credentials.json", "/etc/passwd"] {
            assert!(read(&root, path).is_err());
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("readme"), root.join("alias")).unwrap();
            assert!(read(&root, "alias").is_err());
        }
        std::fs::hard_link(root.join("readme"), root.join("copy")).unwrap();
        #[cfg(unix)]
        assert!(read(&root, "copy").is_err());
        assert!(safe_text(vec![b'x'; LIMIT as usize + 1].as_slice()).is_err());
    }

    #[test]
    fn changes_compare_only_the_selected_blob() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::write(root.join("code.txt"), "before\n").unwrap();
        let git = |args: &[&str]| {
            assert!(Command::new("/usr/bin/git")
                .current_dir(root)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                    "-c",
                    "core.hooksPath=/dev/null"
                ])
                .args(args)
                .output()
                .unwrap()
                .status
                .success());
        };
        git(&["init", "-q"]);
        git(&["add", "code.txt"]);
        git(&["commit", "-qm", "Save initial version"]);
        let result = diff(root, "code.txt", "after\n").unwrap();
        assert!(result.starts_with("@@ ") && result.contains("-before\n+after"));
        assert!(!result.contains("committed"));
        assert!(diff(root, "code.txt", "before\n").is_err());
    }
}
