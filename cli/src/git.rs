//! Git checkouts: finding the root, reading remotes the way the desktop app
//! does (`onboarding::discovery`), refusing folders that are too broad
//! (`sources::too_broad`), and keeping pulled files out of commits.

use crate::error::{Error, Result};
use crate::files::digest;
use crate::paths::{canonical, display};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Command, Output},
};

/// Mirrors `discovery::source_git_root`: the nearest folder with a `.git`
/// entry, never the home folder or anything above it.
pub fn checkout_root(path: &Path, home: Option<&Path>) -> Result<Option<PathBuf>> {
    let path =
        canonical(path).map_err(|_| Error::failed(format!("Can't open {}", display(path))))?;
    Ok(path
        .ancestors()
        .take_while(|root| !home.is_some_and(|home| home.starts_with(root)))
        .find(|root| root.join(".git").exists())
        .map(Path::to_path_buf))
}

/// The home folder, canonical so it compares with canonical checkout paths.
pub fn canonical_home() -> Option<PathBuf> {
    crate::paths::home()
        .ok()
        .map(|home| canonical(&home).unwrap_or(home))
}

/// Mirrors `discovery::git_metadata` (16 KB) and `indexer::small_git_file`
/// (8 KB): a small regular file's text.
fn small_file(path: &Path, limit: u64) -> Option<String> {
    let metadata = fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > limit {
        return None;
    }
    let mut text = String::new();
    fs::File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_string(&mut text)
        .ok()?;
    (text.len() as u64 <= limit).then_some(text)
}

fn git_metadata(path: &Path) -> Option<String> {
    small_file(path, 16 * 1024)
}

/// Mirrors `indexer::claude_memory_root` for a checkout root: the main
/// checkout of a linked worktree when Git's files agree, otherwise the
/// checkout itself.
pub fn main_checkout(checkout: &Path) -> Option<PathBuf> {
    let home = canonical_home();
    let dot_git = checkout.join(".git");
    if dot_git.is_dir() && dot_git.join("HEAD").is_file() {
        return Some(checkout.to_path_buf());
    }
    let pointer = small_file(&dot_git, 8192)?;
    let gitdir = pointer
        .trim()
        .strip_prefix("gitdir:")
        .map(str::trim)
        .filter(|path| !path.is_empty())?;
    let gitdir = canonical(&checkout.join(gitdir)).ok()?;
    if !gitdir.join("HEAD").is_file() {
        return None;
    }
    if let Some(common) = small_file(&gitdir.join("commondir"), 8192)
        .and_then(|text| canonical(&gitdir.join(text.trim())).ok())
    {
        let matching_worktree = gitdir.parent() == Some(common.join("worktrees").as_path())
            && small_file(&gitdir.join("gitdir"), 8192)
                .and_then(|back| canonical(&gitdir.join(back.trim())).ok())
                .as_deref()
                == Some(dot_git.as_path());
        if let Some(main) = common.parent().filter(|main| {
            matching_worktree
                && common.ends_with(".git")
                && common.join("HEAD").is_file()
                && !home.as_ref().is_some_and(|home| home.starts_with(main))
        }) {
            return Some(main.to_path_buf());
        }
    }
    Some(checkout.to_path_buf())
}

fn resolved(path: &Path) -> PathBuf {
    canonical(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Mirrors `discovery::git_dirs`: the checkout's Git folder and the common
/// folder it shares with other worktrees.
fn git_dirs(root: &Path) -> Option<(PathBuf, PathBuf)> {
    let git = root.join(".git");
    if git.is_dir() {
        let directory = canonical(&git).ok()?;
        return Some((directory.clone(), directory));
    }
    let value = git_metadata(&git)?;
    let target = value.trim().strip_prefix("gitdir:")?.trim();
    if target.is_empty() {
        return None;
    }
    let directory = resolved(&root.join(target));
    let common = match git_metadata(&directory.join("commondir")) {
        Some(common) if !common.trim().is_empty() => resolved(&directory.join(common.trim())),
        _ => directory.clone(),
    };
    Some((directory, common))
}

/// Mirrors `discovery::remote_urls` without the display-only include lookup:
/// remote URLs from the checkout's own config, origin first.
fn remote_urls(root: &Path) -> Result<(Vec<String>, Vec<String>)> {
    if !root.join(".git").exists() {
        return Ok(Default::default());
    }
    let (directory, common) = git_dirs(root).ok_or("Invalid Git directory")?;
    let config = if directory.join("config").is_file() {
        directory.join("config")
    } else if common != directory {
        common.join("config")
    } else {
        return Ok(Default::default());
    };
    let file = fs::File::open(config).map_err(|error| error.to_string())?;
    let mut other = Vec::new();
    let mut origin = Vec::new();
    let mut current = String::new();
    for line in BufReader::new(file.take(1_000_000)).lines() {
        let line = match line {
            Ok(line) => line,
            Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
                return Ok(Default::default())
            }
            Err(error) => return Err(Error::failed(error.to_string())),
        };
        let line = line.trim();
        if line.starts_with('[') {
            current = line.to_owned();
        } else if current.starts_with("[remote ") {
            if let Some((key, value)) = line.split_once('=') {
                if key.trim() == "url" {
                    let urls = if current == "[remote \"origin\"]" {
                        &mut origin
                    } else {
                        &mut other
                    };
                    urls.push(value.trim().trim_matches('"').to_owned());
                }
            }
        }
    }
    Ok((origin, other))
}

/// Mirrors `discovery::normalize_remote`.
pub fn normalize_remote(raw: &str) -> Option<String> {
    let raw = raw.trim().trim_end_matches('/').trim_end_matches(".git");
    let url = if raw.contains("://") {
        reqwest::Url::parse(raw).ok()?
    } else {
        let (host, path) = raw.split_once(':')?;
        reqwest::Url::parse(&format!("ssh://{}/{}", host.rsplit('@').next()?, path)).ok()?
    };
    if !["https", "http", "ssh", "git"].contains(&url.scheme()) {
        return None;
    }
    let mut host = url.host_str()?.to_lowercase();
    let path = url.path().trim_matches('/').trim_end_matches(".git");
    let path = if host == "github.com" {
        path.to_lowercase()
    } else {
        path.to_string()
    };
    if let Some(port) = url
        .port()
        .filter(|port| !matches!((url.scheme(), *port), ("ssh", 22) | ("git", 9418)))
    {
        host = format!("{host}:{port}");
    }
    if path.is_empty() {
        return None;
    }
    Some(format!("{host}/{path}"))
}

/// Mirrors `discovery::key_for_remote`.
pub fn key_for_remote(url: &str) -> Option<String> {
    normalize_remote(url).map(|value| digest(format!("orka-remote-v1:{value}").as_bytes()))
}

/// The checkout's remote keys, as `discovery::remote_keys` computes them,
/// and its main key, as `discovery::remote_key` does.
pub struct Remotes {
    pub keys: Result<Vec<String>>,
    pub primary: Option<String>,
}

pub fn remotes(root: &Path) -> Remotes {
    match remote_urls(root) {
        Ok((origin, other)) => Remotes {
            primary: origin
                .last()
                .or(other.first())
                .and_then(|url| key_for_remote(url)),
            keys: Ok(origin
                .iter()
                .chain(&other)
                .filter_map(|url| key_for_remote(url))
                .collect()),
        },
        Err(error) => Remotes {
            keys: Err(error),
            primary: None,
        },
    }
}

/// Mirrors `sources::too_broad`, plus common Linux and Windows system folders.
pub fn too_broad(root: &Path, home: Option<&Path>) -> Option<&'static str> {
    if root.parent().is_none() {
        return Some("It is the top of the disk.");
    }
    if let Some(home) = home {
        if root == home {
            return Some("It is your home folder.");
        }
        if home.starts_with(root) {
            return Some("It contains your home folder.");
        }
        if root.starts_with(home.join("Library")) {
            return Some("It is inside your Library folder.");
        }
    }
    let depth = root.components().count();
    if root.starts_with("/Volumes") && depth <= 3 {
        return Some("It is the top of a drive.");
    }
    #[cfg(target_os = "macos")]
    if is_mount_root(root) {
        return Some("It is the top of a drive.");
    }
    if root.starts_with("/System")
        || root.starts_with("/Library")
        || [
            "/Applications",
            "/Users",
            "/private",
            "/private/var",
            "/private/etc",
            "/var",
            "/usr",
            "/opt",
            "/etc",
            "/bin",
            "/boot",
            "/dev",
            "/home",
            "/lib",
            "/lib64",
            "/media",
            "/mnt",
            "/proc",
            "/root",
            "/run",
            "/sbin",
            "/srv",
            "/sys",
            "/tmp",
        ]
        .iter()
        .any(|system| root == Path::new(system))
        || windows_system_folder(root, home)
    {
        return Some("It is a system folder.");
    }
    None
}

/// The top of a drive on macOS: a folder on a different device from its
/// parent, where the app's macOS `sources::is_mount_root` asks `statfs` for
/// the mount point. Only on macOS: Linux and Windows containers often
/// bind-mount a checkout, which would look like the top of a drive.
#[cfg(target_os = "macos")]
fn is_mount_root(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Some(parent) = path.parent() else {
        return true;
    };
    match (fs::metadata(path), fs::metadata(parent)) {
        (Ok(path), Ok(parent)) => path.dev() != parent.dev(),
        _ => false,
    }
}

fn windows_system_folder(root: &Path, home: Option<&Path>) -> bool {
    if !cfg!(windows) {
        return false;
    }
    let mut folders: Vec<PathBuf> = [
        "SystemRoot",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
    ]
    .iter()
    .filter_map(std::env::var_os)
    .map(|path| resolved(Path::new(&path)))
    .collect();
    folders.extend(home.and_then(Path::parent).map(Path::to_path_buf));
    folders
        .iter()
        .any(|folder| root.starts_with(folder) && (root == folder || folder.ends_with("Windows")))
}

/// Runs Git in `root` without inherited `GIT_*` settings, as the app does.
fn git(root: &Path, args: &[&str]) -> Result<Output> {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            command.env_remove(name);
        }
    }
    command
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|_| Error::failed("thencee needs Git. Install Git and try again."))
}

/// Mirrors `indexer::git_instruction_allowed` for a file in a checkout:
/// whether Git would let it be committed. thencee's own block in the exclude
/// file doesn't count, so a pulled instruction file can be shared back.
pub fn not_ignored(root: &Path, relative: &str) -> Result<bool> {
    let output = git(root, &["check-ignore", "--verbose", "--", relative])?;
    match output.status.code() {
        // The rule that decided, as `<source>:<line>:<pattern>`.
        Some(0) => managed(
            root,
            String::from_utf8_lossy(&output.stdout)
                .split('\t')
                .next()
                .unwrap_or_default(),
        ),
        Some(1) => Ok(true),
        _ => Err(Error::failed(format!(
            "Can't check Git's ignore rules for {relative}"
        ))),
    }
}

/// The tracked files under the given top-level folders or files, relative to the checkout.
pub fn tracked(root: &Path, tops: &BTreeSet<String>) -> Result<BTreeSet<String>> {
    if tops.is_empty() {
        return Ok(BTreeSet::new());
    }
    let mut args = vec!["--literal-pathspecs", "ls-files", "-z", "--"];
    args.extend(tops.iter().map(String::as_str));
    let output = git(root, &args)?;
    if !output.status.success() {
        return Err(Error::failed("Can't list the files Git tracks here"));
    }
    Ok(output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
        .map(|path| String::from_utf8_lossy(path).into_owned())
        .collect())
}

const BLOCK_START: &str = "# thencee: files written by `thencee pull`";
const BLOCK_END: &str = "# thencee: end";

/// The first line of the block for the checkout at `root`. Linked worktrees
/// share one exclude file, so each keeps its own block.
fn block_start(root: &Path) -> String {
    let root: String = root
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    format!("{BLOCK_START} in {root} (managed; edits inside are replaced)")
}

/// The checkouts of this repository, canonical: its main worktree and the
/// linked ones that are still there. `None` when Git can't list them.
pub fn worktrees(root: &Path) -> Option<Vec<PathBuf>> {
    let output = git(root, &["worktree", "list", "--porcelain"]).ok()?;
    if !output.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.strip_prefix("worktree "))
            .filter_map(|path| canonical(Path::new(path)).ok())
            .collect(),
    )
}

/// Writes `paths` (relative to the checkout) into the checkout's managed block
/// of `info/exclude`, never `.gitignore`. The file is found the way the app's
/// `env::files::exclude` finds it, so worktrees share it. The blocks of the
/// other `worktrees` stay as they are, and those of worktrees that are gone
/// go; without the list, every other block stays.
pub fn exclude(
    root: &Path,
    paths: &BTreeSet<String>,
    worktrees: Option<&[PathBuf]>,
) -> Result<PathBuf> {
    let file = exclude_file(root)?;
    let current = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => {
            return Err(Error::failed(format!(
                "Can't read {}: {error}",
                display(&file)
            )))
        }
    };
    let live: Option<BTreeSet<String>> =
        worktrees.map(|worktrees| worktrees.iter().map(|path| block_start(path)).collect());
    let updated = with_block(&current, &block_start(root), paths, live.as_ref());
    if updated != current {
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        crate::files::atomic(&file, updated.as_bytes())?;
    }
    Ok(file)
}

fn exclude_file(root: &Path) -> Result<PathBuf> {
    let output = git(
        root,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "info/exclude",
        ],
    )?;
    if !output.status.success() {
        return Err(Error::failed("Can't find this checkout's Git exclude file"));
    }
    Ok(PathBuf::from(
        String::from_utf8(output.stdout)
            .map_err(|_| "Invalid Git path")?
            .trim_end_matches(['\r', '\n']),
    ))
}

/// Whether a rule `git check-ignore --verbose` names is a line of one of
/// thencee's blocks in the exclude file.
fn managed(root: &Path, rule: &str) -> Result<bool> {
    let Ok(text) = fs::read_to_string(exclude_file(root)?) else {
        return Ok(false);
    };
    let lines: Vec<&str> = text.lines().collect();
    for (start, end) in blocks(&lines) {
        for (index, line) in lines.iter().enumerate().take(end).skip(start + 1) {
            if let Some(source) = rule.strip_suffix(&format!(":{}:{line}", index + 1)) {
                return Ok(Path::new(source).ends_with("info/exclude"));
            }
        }
    }
    Ok(false)
}

/// thencee's blocks in an exclude file's lines, as the indexes of their start
/// and end lines. A start with no end before the next start, or before the
/// end of the file, makes no block: what follows it may be yours.
fn blocks(lines: &[&str]) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut open = None;
    for (index, line) in lines.iter().enumerate() {
        if line.starts_with(BLOCK_START) {
            open = Some(index);
        } else if *line == BLOCK_END {
            if let Some(start) = open.take() {
                found.push((start, index));
            }
        }
    }
    found
}

/// Replaces the managed block that begins with `start` in an exclude file's
/// text where it stands, keeping everything else as it is, so pulls in
/// several worktrees leave the shared file stable. A new block goes at the
/// end after a blank line. Given the start lines of the `live` worktrees'
/// blocks, any other block goes too: a removed worktree's, or one from
/// earlier builds, which named no worktree. A block that goes takes the
/// blank line that separates it. A start line of such a block with no end
/// goes, and the lines after it stay.
fn with_block(
    text: &str,
    start: &str,
    paths: &BTreeSet<String>,
    live: Option<&BTreeSet<String>>,
) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let replaced = |line: &str| line == start || live.is_some_and(|live| !live.contains(line));
    let found: BTreeMap<usize, usize> = blocks(&lines)
        .into_iter()
        .filter(|(first, _)| replaced(lines[*first]))
        .collect();
    let mut block = Vec::new();
    if !paths.is_empty() {
        block.push(start.to_owned());
        block.extend(paths.iter().map(|path| pattern(path)));
        block.push(BLOCK_END.to_owned());
    }
    let mut out: Vec<String> = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        let line = lines[index];
        let Some(&last) = found.get(&index) else {
            if !(line.starts_with(BLOCK_START) && replaced(line)) {
                out.push(line.to_owned());
            }
            index += 1;
            continue;
        };
        index = last + 1;
        // The block goes in the first one's place; any other copy goes.
        if line == start && !block.is_empty() {
            out.append(&mut block);
        } else if out.last().is_some_and(|line| line.trim().is_empty()) {
            out.pop();
        } else if out.is_empty() && lines.get(index).is_some_and(|line| line.trim().is_empty()) {
            index += 1;
        }
    }
    if !block.is_empty() {
        while out.last().is_some_and(|line| line.trim().is_empty()) {
            out.pop();
        }
        if !out.is_empty() {
            out.push(String::new());
        }
        out.append(&mut block);
    }
    let mut result = out.join("\n");
    if !result.is_empty() {
        result.push('\n');
    }
    result
}

/// An exclude pattern matching exactly one path from the checkout root,
/// escaped as the app's `env::files::exclude` escapes it. Folder paths end in `/`.
fn pattern(path: &str) -> String {
    let mut escaped = String::from("/");
    for c in path.chars() {
        if matches!(c, '\\' | '*' | '?' | '[' | ']' | '#' | '!' | ' ') {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remotes_normalize_like_the_app() {
        for url in [
            "git@github.com:Org/Repo.git",
            "https://github.com/org/repo",
            "ssh://git@github.com:22/org/repo.git",
            "https://github.com/ORG/REPO/",
        ] {
            assert_eq!(
                normalize_remote(url).as_deref(),
                Some("github.com/org/repo"),
                "{url}"
            );
        }
        assert_eq!(
            normalize_remote("https://gitlab.example.com:8443/Team/App.git").as_deref(),
            Some("gitlab.example.com:8443/Team/App")
        );
        assert_eq!(normalize_remote("file:///tmp/repo"), None);
        assert_eq!(
            key_for_remote("git@github.com:org/repo.git").unwrap(),
            digest(b"orka-remote-v1:github.com/org/repo")
        );
    }

    #[test]
    fn remotes_come_from_the_checkout_config() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join(".git")).unwrap();
        fs::write(
            root.path().join(".git/config"),
            "[core]\n\tbare = false\n[remote \"upstream\"]\n\turl = https://github.com/org/upstream.git\n[remote \"origin\"]\n\turl = git@github.com:me/fork.git\n",
        )
        .unwrap();
        let remotes = remotes(root.path());
        assert_eq!(
            remotes.primary,
            key_for_remote("git@github.com:me/fork.git")
        );
        assert_eq!(
            remotes.keys.unwrap(),
            [
                key_for_remote("git@github.com:me/fork.git").unwrap(),
                key_for_remote("https://github.com/org/upstream.git").unwrap()
            ]
        );
    }

    #[test]
    fn worktree_remotes_use_the_common_config() {
        let main = tempfile::tempdir().unwrap();
        let worktree = tempfile::tempdir().unwrap();
        let admin = main.path().join(".git/worktrees/feature");
        fs::create_dir_all(&admin).unwrap();
        fs::write(admin.join("commondir"), "../..\n").unwrap();
        fs::write(
            main.path().join(".git/config"),
            "[remote \"origin\"]\n\turl = https://github.com/org/repo\n",
        )
        .unwrap();
        fs::write(
            worktree.path().join(".git"),
            format!("gitdir: {}\n", admin.display()),
        )
        .unwrap();
        assert_eq!(
            remotes(worktree.path()).primary,
            key_for_remote("https://github.com/org/repo")
        );
    }

    #[test]
    fn refuses_broad_folders() {
        let home = Path::new("/Users/me");
        assert!(too_broad(Path::new("/"), Some(home)).is_some());
        assert_eq!(too_broad(home, Some(home)), Some("It is your home folder."));
        assert_eq!(
            too_broad(Path::new("/Users"), Some(home)),
            Some("It contains your home folder.")
        );
        assert!(too_broad(Path::new("/Users/me/Library/Mobile Documents"), Some(home)).is_some());
        assert!(too_broad(Path::new("/Volumes/Backup"), Some(home)).is_some());
        assert!(too_broad(Path::new("/etc"), Some(home)).is_some());
        assert!(too_broad(Path::new("/home"), None).is_some());
        assert_eq!(too_broad(Path::new("/Users/me/code/app"), Some(home)), None);
    }

    #[test]
    fn checkout_root_stops_at_home() {
        let home = tempfile::tempdir().unwrap();
        let home = canonical(home.path()).unwrap();
        fs::create_dir_all(home.join(".git")).unwrap();
        fs::create_dir_all(home.join("notes/deep")).unwrap();
        assert_eq!(
            checkout_root(&home.join("notes/deep"), Some(&home)).unwrap(),
            None
        );
        fs::create_dir_all(home.join("notes/.git")).unwrap();
        assert_eq!(
            checkout_root(&home.join("notes/deep"), Some(&home)).unwrap(),
            Some(home.join("notes"))
        );
    }

    #[test]
    fn exclude_block_is_replaced_in_place() {
        let paths = BTreeSet::from([
            ".thencee/".to_owned(),
            ".claude/skills/my skill/".to_owned(),
        ]);
        let start = block_start(Path::new("/work/app"));
        assert_eq!(
            start,
            format!("{BLOCK_START} in /work/app (managed; edits inside are replaced)")
        );
        let text = with_block("# mine\n*.log\n", &start, &paths, None);
        assert_eq!(
            text,
            format!(
                "# mine\n*.log\n\n{start}\n/.claude/skills/my\\ skill/\n/.thencee/\n{BLOCK_END}\n"
            )
        );
        assert_eq!(with_block(&text, &start, &paths, None), text);
        let fewer = with_block(
            &text,
            &start,
            &BTreeSet::from([".thencee/".to_owned()]),
            None,
        );
        assert_eq!(
            fewer,
            format!("# mine\n*.log\n\n{start}\n/.thencee/\n{BLOCK_END}\n")
        );
        assert_eq!(
            with_block(&fewer, &start, &BTreeSet::new(), None),
            "# mine\n*.log\n"
        );
    }

    /// Pulls in two worktrees, in any order, leave the shared file as it is.
    #[test]
    fn blocks_stay_where_they_are() {
        let first = block_start(Path::new("/work/app"));
        let second = block_start(Path::new("/work/feature"));
        let paths = BTreeSet::from(["AGENTS.md".to_owned()]);
        let text = with_block("# mine\n", &first, &paths, None);
        let both = with_block(&text, &second, &paths, None);
        assert_eq!(
            both,
            format!(
                "# mine\n\n{first}\n/AGENTS.md\n{BLOCK_END}\n\n{second}\n/AGENTS.md\n{BLOCK_END}\n"
            )
        );
        let mut text = both.clone();
        for start in [&first, &second, &first, &first, &second] {
            text = with_block(&text, start, &paths, None);
            assert_eq!(text, both);
        }
        // A block that changes stays in its place, and one that empties goes
        // with the blank line before it.
        let more = BTreeSet::from(["AGENTS.md".to_owned(), "CLAUDE.md".to_owned()]);
        assert_eq!(
            with_block(&both, &first, &more, None),
            format!("# mine\n\n{first}\n/AGENTS.md\n/CLAUDE.md\n{BLOCK_END}\n\n{second}\n/AGENTS.md\n{BLOCK_END}\n")
        );
        assert_eq!(
            with_block(&both, &first, &BTreeSet::new(), None),
            format!("# mine\n\n{second}\n/AGENTS.md\n{BLOCK_END}\n")
        );
        let alone = with_block("", &first, &paths, None);
        assert_eq!(
            with_block(
                &with_block(&alone, &second, &paths, None),
                &first,
                &BTreeSet::new(),
                None
            ),
            format!("{second}\n/AGENTS.md\n{BLOCK_END}\n")
        );
    }

    /// The blocks of worktrees that are gone go, as does the block of earlier
    /// builds, which named no worktree. Live worktrees' blocks stay.
    #[test]
    fn blocks_of_worktrees_that_are_gone_go() {
        let start = block_start(Path::new("/work/app"));
        let live = block_start(Path::new("/work/feature"));
        let gone = block_start(Path::new("/work/removed"));
        let unnamed = format!("{BLOCK_START} (managed; edits inside are replaced)");
        let paths = BTreeSet::from(["AGENTS.md".to_owned()]);
        let text = format!(
            "# mine\n\n{unnamed}\n/AGENTS.md\n{BLOCK_END}\n\n{start}\n/AGENTS.md\n{BLOCK_END}\n\n{gone}\n/CLAUDE.md\n{BLOCK_END}\n\n{live}\n/AGENTS.md\n{BLOCK_END}\n{gone}\n*.log\n"
        );
        let worktrees = BTreeSet::from([start.clone(), live.clone()]);
        assert_eq!(
            with_block(&text, &start, &paths, Some(&worktrees)),
            format!("# mine\n\n{start}\n/AGENTS.md\n{BLOCK_END}\n\n{live}\n/AGENTS.md\n{BLOCK_END}\n*.log\n")
        );
        // When Git can't list the worktrees, every other block stays.
        assert_eq!(with_block(&text, &start, &paths, None), text);
    }

    #[test]
    fn a_block_without_its_end_keeps_the_lines_after_it() {
        let start = block_start(Path::new("/work/app"));
        let other = block_start(Path::new("/work/other"));
        let paths = BTreeSet::from([".thencee/".to_owned()]);
        let text = format!("# mine\n{start}\n/.thencee/\n*.log\n");
        assert_eq!(
            with_block(&text, &start, &paths, None),
            format!("# mine\n/.thencee/\n*.log\n\n{start}\n/.thencee/\n{BLOCK_END}\n")
        );
        // Another worktree's block after an unfinished one of ours stays whole.
        let text = format!("{start}\n*.log\n{other}\n/AGENTS.md\n{BLOCK_END}\n");
        assert_eq!(
            with_block(&text, &start, &BTreeSet::new(), None),
            format!("*.log\n{other}\n/AGENTS.md\n{BLOCK_END}\n")
        );
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(blocks(&lines), [(2, 4)]);
    }
}
