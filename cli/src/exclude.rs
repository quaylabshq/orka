//! thencee's blocks in Git's exclude file (`info/exclude`), which every
//! worktree of a repository shares, written the way the app's
//! `env::files::exclude` writes its own.

use crate::error::{Error, Result};
use crate::git;
use crate::paths::{canonical, display};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

const BLOCK_START: &str = "# thencee: files written by `thencee pull`";
const BLOCK_NOTE: &str = " (managed; edits inside are replaced)";
const BLOCK_END: &str = "# thencee: end";

/// The first line of the block for the checkout at `root`. Linked worktrees
/// share one exclude file, so each keeps its own block.
fn block_start(root: &Path) -> String {
    let root: String = root
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    format!("{BLOCK_START} in {root}{BLOCK_NOTE}")
}

/// The checkout a block's first line names.
fn named(line: &str) -> Option<&str> {
    line.strip_prefix(BLOCK_START)?
        .strip_prefix(" in ")?
        .strip_suffix(BLOCK_NOTE)
}

/// A checkout of this repository, whose block stays.
pub struct Checkout {
    pub path: PathBuf,
    /// Whether its folder is there: a locked worktree's may be on a drive
    /// that isn't mounted.
    pub readable: bool,
}

/// The checkouts of this repository: the worktrees Git lists that are still
/// there or that `git worktree lock` keeps, and those that blocks name and
/// that are still checkouts of this repository. Git doesn't list a checkout
/// whose Git folder is elsewhere, as with `--separate-git-dir` or a
/// submodule, where it names that folder instead, nor one moved by hand.
/// `None` when Git can't list its worktrees.
pub fn checkouts(root: &Path) -> Option<Vec<Checkout>> {
    let common = git::common_dir(root)?;
    let mut found = Vec::new();
    for worktree in git::worktrees(root)? {
        match canonical(&worktree.path) {
            Ok(path) if path == common => {}
            Ok(path) => found.push(Checkout {
                path,
                readable: true,
            }),
            // With this system's separators, which Git's `C:/` lacks.
            Err(_) if worktree.locked => found.push(Checkout {
                path: worktree.path.components().collect(),
                readable: false,
            }),
            Err(_) => {}
        }
    }
    let text = fs::read_to_string(git::exclude_file(root).ok()?).unwrap_or_default();
    for named in text.lines().filter_map(named) {
        let Ok(path) = canonical(Path::new(named)) else {
            continue;
        };
        if !found.iter().any(|checkout| checkout.path == path) && git::checkout_of(&path, &common) {
            found.push(Checkout {
                path,
                readable: true,
            });
        }
    }
    Some(found)
}

/// Writes `paths` (relative to the checkout) into the checkout's managed block
/// of `info/exclude`, never `.gitignore`. The file is found the way the app's
/// `env::files::exclude` finds it, so worktrees share it. The blocks of the
/// other `checkouts` stay as they are, and those of checkouts that are gone
/// go; without the list, every other block stays.
pub fn update(
    root: &Path,
    paths: &BTreeSet<String>,
    checkouts: Option<&[Checkout]>,
) -> Result<PathBuf> {
    let file = git::exclude_file(root)?;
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
    let live: Option<BTreeSet<String>> = checkouts.map(|checkouts| {
        checkouts
            .iter()
            .map(|checkout| block_start(&checkout.path))
            .collect()
    });
    let updated = with_block(&current, &block_start(root), paths, live.as_ref());
    if updated != current {
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        crate::files::atomic(&file, updated.as_bytes())?;
    }
    Ok(file)
}

/// Whether a rule `git check-ignore --verbose` names is a line of one of
/// thencee's blocks in the exclude file.
pub fn managed(root: &Path, rule: &str) -> Result<bool> {
    let Ok(text) = fs::read_to_string(git::exclude_file(root)?) else {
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
