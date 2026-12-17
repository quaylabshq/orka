//! A clean tracked skill can move once per checkout after publication.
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
    git_dir: PathBuf,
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
                if paths::OS_METADATA_FOLDERS
                    .contains(&entry.file_name().to_string_lossy().as_ref())
                {
                    continue;
                }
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
    let mut expected = BTreeMap::new();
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
        for (key, file) in &manifest {
            let mode = if file["executable"] == true {
                "100755"
            } else {
                "100644"
            };
            expected.insert(format!("{package}/{key}"), mode);
        }
        paths.push(path);
    }
    if paths.is_empty() {
        return Err("There is no project copy to move. Check the global skill instead.".into());
    }
    // The filesystem alone cannot tell us what Git recorded. A checkout
    // can materialize a symlink as text or ignore the executable bit.
    let indexed = inspect(&root, &["ls-files", "-v", "-z", "--stage"], &packages)?;
    let mut tracked = Vec::new();
    for entry in indexed.split_terminator('\0') {
        let (fields, path) = entry.split_once('\t').ok_or(DIRTY)?;
        let (mode, rest) = fields
            .strip_prefix("H ")
            .and_then(|s| s.split_once(' '))
            .ok_or(DIRTY)?;
        if !rest.ends_with(" 0") || expected.remove(path) != Some(mode) {
            return Err(DIRTY.into());
        }
        tracked.push(path.to_owned());
    }
    if !expected.is_empty() {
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
        git_dir,
    })
}

// Keep the receipt in this worktree's own Git directory. Restoring a
// tracked file or switching branches must not repeatedly remove it.
fn receipt(git_dir: &Path, name: &str) -> PathBuf {
    git_dir.join(format!("thencee-moved-{}", digest(name.as_bytes())))
}

pub fn pending(root: &Path, name: &str) -> bool {
    !name.starts_with('.')
        && !name.contains('/')
        && paths::safe_relative(name).is_ok()
        && FOLDERS
            .iter()
            .any(|folder| root.join(folder).join(name).join("SKILL.md").is_file())
        && checkout::git_dirs(root).is_some_and(|(dir, _)| {
            fs::symlink_metadata(receipt(&dir, name))
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        })
}

// Git will lock the private index, so reserve the real index during the
// final local checks and unlink. A branch switch must not race the move.
struct IndexLock(PathBuf);

impl Drop for IndexLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

pub fn automatic(
    root: &Path,
    global: &Path,
    name: &str,
    files: &Value,
    fingerprint: &str,
) -> Result<bool> {
    if !pending(root, name) {
        return Ok(false);
    }
    let (_, git_dir) = checkout::fingerprint(&checkout::canonical(root).map_err(|_| UNSAFE)?)?;
    let lock = git_dir.join("index.lock");
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock)
        .map_err(|_| "Git is busy. Finish the current operation before moving this skill.")?;
    let _lock = IndexLock(lock);
    let checked = review(root, global, name, files)?;
    if checked.git_dir != git_dir || checked.fingerprint != fingerprint {
        return Err("The skill or checkout changed during sync. Try again.".into());
    }
    let dir = &checked.git_dir;
    if [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-apply",
        "rebase-merge",
        "sequencer",
    ]
    .iter()
    .any(|entry| dir.join(entry).try_exists().unwrap_or(true))
        || !fs::symlink_metadata(dir.join("index")).is_ok_and(|m| m.is_file() && regular(&m))
    {
        return Err("Git is busy. Finish the current operation before moving this skill.".into());
    }
    // Git still checks the tracked files under its lock, but works on a
    // private index. The user's staged changes remain byte-for-byte intact.
    let marker = receipt(dir, name);
    fs::create_dir(&marker).map_err(|e| e.to_string())?;
    let temporary = marker.join("index");
    let result = (|| {
        fs::copy(dir.join("index"), &temporary).map_err(|e| e.to_string())?;
        remove(root, &checked, Some(&temporary))
    })();
    let _ = fs::remove_file(temporary);
    if result.is_err() && checked.paths.iter().all(|p| p.join("SKILL.md").is_file()) {
        let _ = fs::remove_dir(&marker);
    }
    result.map(|()| true)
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
    let marker = receipt(&reviewed.git_dir, name);
    match fs::create_dir(&marker) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.to_string()),
    }
    remove(root, &reviewed, None)
}

fn remove(root: &Path, reviewed: &Review, temporary: Option<&Path>) -> Result<()> {
    // Never force, recurse, or stage unrelated changes. Git checks for edits
    // again under its own index lock.
    let mut command = git(root, &["rm", "--quiet"]);
    if let Some(index) = temporary {
        command.env("GIT_INDEX_FILE", index);
    }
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
