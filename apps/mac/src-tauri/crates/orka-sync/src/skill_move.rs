//! A Git-tracked skill can leave a checkout only after an explicit review.
//! The global installation and the published manifest are read-only here.
use orka_core::{checkout, digest, paths};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const FOLDERS: [&str; 2] = [".agents/skills", ".claude/skills"];
pub const MULTIPLE_SOURCES: &str =
    "Another shared skill uses this global folder. Resolve which skill owns it before removing the project copy.";
const DIRTY: &str = "Review the skill’s staged, uncommitted or untracked files before moving it.";
const MISMATCH: &str =
    "The project, global and published skills must match. Review the files and sync again.";
const UNSAFE: &str =
    "Move to global requires regular files and folders without links or nested repositories.";

type Result<T> = std::result::Result<T, String>;

#[derive(Debug)]
pub struct Review {
    pub paths: Vec<PathBuf>,
    pub fingerprint: String,
    tracked: Vec<String>,
}

fn git(root: &Path, args: &[&str]) -> Command {
    let mut git = checkout::command(
        root,
        &[
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
        ],
    );
    git.env("GIT_OPTIONAL_LOCKS", "0").args(args);
    git
}

fn inspect(root: &Path, args: &[&str], paths: &[String]) -> Result<String> {
    let output = git(root, args)
        .arg("--")
        .args(paths)
        .output()
        .map_err(|_| checkout::NEEDS_GIT)?;
    if !output.status.success() {
        return Err("Git could not verify this skill. Check the repository and try again.".into());
    }
    String::from_utf8(output.stdout).map_err(|_| "Git returned an unsupported file name.".into())
}

/// One read for the whole checkout, only when local skill directories exist.
/// This is a menu hint. Both review and confirmation recheck the actual index.
pub fn tracked_skills(root: &Path) -> Result<BTreeSet<String>> {
    let entries = inspect(
        root,
        &["ls-files", "-z", "--cached"],
        &FOLDERS.map(String::from),
    )?;
    Ok(entries
        .split_terminator('\0')
        .filter_map(|entry| {
            let (path, _) = entry.rsplit_once('/')?;
            FOLDERS.iter().find_map(|folder| {
                let relative = path.strip_prefix(folder)?.strip_prefix('/')?;
                relative.split('/').next().map(str::to_owned)
            })
        })
        .collect())
}

fn regular(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    metadata.is_dir() || metadata.is_file()
}

fn directory(path: &Path) -> Result<()> {
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && regular(&m)) {
        return Err(UNSAFE.into());
    }
    Ok(())
}

// Validate the entire package, including ignored files, without following a
// link, reading an unexpected file or walking an unbounded directory tree.
fn verify(path: &Path, files: &BTreeMap<&str, &Value>) -> Result<()> {
    let mut pending = vec![path.to_owned()];
    let mut count = 0;
    while let Some(dir) = pending.pop() {
        directory(&dir)?;
        let entries = fs::read_dir(&dir).map_err(|e| e.to_string())?;
        for item in entries {
            let entry = item.map_err(|e| e.to_string())?;
            let file = entry.path();
            let rel = file.strip_prefix(path).map_err(|_| UNSAFE)?;
            if paths::is_os_metadata_path(rel) {
                continue;
            }
            let key = paths::portable_relative(rel).map_err(|_| UNSAFE)?;
            let meta = fs::symlink_metadata(&file).map_err(|e| e.to_string())?;
            if !regular(&meta) || entry.file_name().eq_ignore_ascii_case(".git") {
                return Err(UNSAFE.into());
            }
            if meta.is_dir() {
                let prefix = format!("{key}/");
                if !files.keys().any(|name| name.starts_with(&prefix)) {
                    return Err(DIRTY.into());
                }
                pending.push(file);
                continue;
            }
            let expected = files.get(key.as_str()).ok_or(DIRTY)?;
            if meta.len() > 1_000_000 || expected["size"] != meta.len() {
                return Err(MISMATCH.into());
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if (meta.permissions().mode() & 0o111 != 0) != (expected["executable"] == true) {
                    return Err(MISMATCH.into());
                }
            }
            if expected["hash"] != digest(&fs::read(file).map_err(|e| e.to_string())?) {
                return Err(MISMATCH.into());
            }
            count += 1;
        }
    }
    if count != files.len() {
        return Err(MISMATCH.into());
    }
    Ok(())
}

pub fn review(root: &Path, global: &Path, name: &str, files: &Value) -> Result<Review> {
    if !root.is_absolute()
        || !global.is_absolute()
        || name.starts_with('.')
        || name.contains('/')
        || paths::safe_relative(name).is_err()
    {
        return Err(UNSAFE.into());
    }
    directory(root)?;
    directory(global)?;
    let root = checkout::canonical(root).map_err(|_| UNSAFE)?;
    let global = checkout::canonical(global).map_err(|_| UNSAFE)?;
    if global.starts_with(&root) || root.starts_with(&global) {
        return Err("The global skill must be outside this repository.".into());
    }
    let (identity, git_dir) = checkout::fingerprint(&root)?;
    let branch = fs::read_to_string(git_dir.join("HEAD")).map_err(|e| e.to_string())?;
    let head = inspect(&root, &["rev-parse", "--verify", "HEAD"], &[])?;
    let mut manifest = BTreeMap::new();
    for file in files.as_array().ok_or(MISMATCH)? {
        let key = file["path"].as_str().ok_or(MISMATCH)?;
        if paths::is_os_metadata(key) {
            continue;
        }
        if paths::safe_relative(key).is_err()
            || paths::is_env_path(key)
            || manifest.insert(key, file).is_some()
            || manifest.len() > 200
        {
            return Err(MISMATCH.into());
        }
    }
    if !manifest.contains_key("SKILL.md") {
        return Err(MISMATCH.into());
    }
    verify(&global, &manifest)?;

    let packages = FOLDERS.map(|base| format!("{base}/{name}"));
    let mut paths = Vec::new();
    let mut tracked = Vec::new();
    'packages: for package in &packages {
        let mut path = root.clone();
        for part in package.split('/') {
            path.push(part);
            match fs::symlink_metadata(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue 'packages,
                Ok(meta) if meta.is_dir() && regular(&meta) => {}
                _ => return Err(UNSAFE.into()),
            }
            if !fs::symlink_metadata(path.join(".git"))
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            {
                return Err(UNSAFE.into());
            }
        }
        verify(&path, &manifest)?;
        tracked.extend(manifest.keys().map(|key| format!("{package}/{key}")));
        paths.push(path);
    }
    if paths.is_empty() {
        return Err("There is no project copy to move. Check the global skill instead.".into());
    }
    // Reject partially tracked packages, merges, skip-worktree and assume-unchanged.
    let indexed = inspect(&root, &["ls-files", "-v", "-z", "--cached"], &packages)?;
    let mut entries = indexed
        .split_terminator('\0')
        .map(|line| line.strip_prefix("H ").ok_or(DIRTY))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    entries.sort_unstable();
    tracked.sort();
    if entries != tracked {
        return Err(DIRTY.into());
    }
    for args in [
        &["diff-index", "--cached", "--quiet", "HEAD"][..],
        &["diff", "--quiet", "--no-ext-diff", "--no-textconv"][..],
    ] {
        inspect(&root, args, &packages).map_err(|_| DIRTY)?;
    }
    let state = json!([identity, branch, head, root, global, tracked, files]);
    Ok(Review {
        paths,
        fingerprint: digest(state.to_string().as_bytes()),
        tracked,
    })
}

pub fn apply(
    root: &Path,
    global: &Path,
    name: &str,
    files: &Value,
    fingerprint: &str,
) -> Result<()> {
    let reviewed = review(root, global, name, files)?;
    if reviewed.fingerprint != fingerprint {
        return Err("The skill or checkout changed. Review the move again.".into());
    }
    // Never force, recurse, or stage unrelated changes. Git checks for edits
    // again under its own index lock and leaves the staged diff for review.
    let mut command = git(root, &["rm", "--quiet"]);
    // Keep short commands compatible with older Git. An entire package with
    // long names can exceed the Windows command-line limit. Pass those paths
    // together on stdin so Git still takes a single index lock.
    let long = reviewed.tracked.iter().map(|s| s.len() + 3).sum::<usize>() > 24_000;
    if long {
        command
            .args(["--pathspec-from-file=-", "--pathspec-file-nul"])
            .stdin(Stdio::piped());
    } else {
        command.arg("--").args(&reviewed.tracked);
    }
    let mut child = command
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Couldn’t stage the removal in Git. {e}"))?;
    let sent = child.stdin.take().map(|mut input| {
        let mut paths = reviewed.tracked.join("\0");
        paths.push('\0');
        input.write_all(paths.as_bytes())
    });
    let status = child.wait().map_err(|e| e.to_string())?;
    if !status.success() || sent.is_some_and(|result| result.is_err()) || reviewed.tracked.iter().any(|file| {
        !matches!(
            fs::symlink_metadata(root.join(file)), Err(e) if e.kind()==std::io::ErrorKind::NotFound
        )
    }) {
        return Err("Git couldn’t finish removing the project skill. Check Git status before retrying. The global skill is unchanged.".into());
    }
    Ok(())
}
