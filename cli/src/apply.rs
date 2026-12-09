//! Writes planned units into a checkout without losing local work, and keeps
//! the record of what the last pull wrote in `~/.thencee/state/`.
//!
//! A unit is written when it is missing, or when it still matches what the
//! last pull wrote. Otherwise the local copy is kept and the incoming version
//! is staged beside it: when someone changed it since the last pull, when
//! thencee didn't write it, when Git tracks it, or when it needs review.

use crate::error::{Error, Result};
use crate::files::{self, digest};
use crate::layout::{Target, Unit};
use crate::paths::{self, display};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs, io,
    path::{Path, PathBuf},
};

/// What the last pull wrote, by path relative to the checkout.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub root: String,
    pub project_id: String,
    #[serde(default)]
    pub source_id: Option<String>,
    pub pulled_at: String,
    #[serde(default)]
    pub files: BTreeMap<String, String>,
    #[serde(default)]
    pub staged: BTreeMap<String, String>,
}

pub fn state_path(root: &Path) -> Result<PathBuf> {
    Ok(paths::state_root()?.join("state").join(format!(
        "{}.json",
        digest(root.to_string_lossy().as_bytes())
    )))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Changed locally since the last pull.
    Changed,
    /// Already there, and not written by thencee.
    Unrecorded,
    /// Tracked by Git.
    Tracked,
    /// The project reviews instruction changes first.
    Review,
}

impl Reason {
    pub fn key(self) -> &'static str {
        match self {
            Reason::Changed => "changed",
            Reason::Unrecorded => "unrecorded",
            Reason::Tracked => "tracked",
            Reason::Review => "review",
        }
    }

    pub fn describe(self) -> &'static str {
        match self {
            Reason::Changed => "changed since the last pull",
            Reason::Unrecorded => "already there and not written by thencee",
            Reason::Tracked => "tracked by Git",
            Reason::Review => "the project reviews instruction changes first",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Added,
    Updated,
    Unchanged,
    Staged(Reason),
    Failed(String),
}

pub struct Report {
    pub state: State,
    /// One outcome per unit, in unit order.
    pub outcomes: Vec<Outcome>,
    /// Files from the last pull that are no longer shared and were removed.
    pub removed: Vec<String>,
    /// Files from the last pull that are no longer shared but were changed, so they stay.
    pub kept: Vec<String>,
}

enum Local {
    Missing,
    Files(BTreeMap<String, String>),
}

/// Applies `units` to `root`. `content` maps a hash to its verified bytes and
/// `tracked` lists the paths Git tracks, relative to the checkout.
pub fn apply(
    root: &Path,
    units: &[Unit],
    content: &HashMap<String, Vec<u8>>,
    previous: &State,
    tracked: &BTreeSet<String>,
) -> Result<Report> {
    let mut files = BTreeMap::new();
    let mut staged = BTreeMap::new();
    let mut outcomes = Vec::new();
    for unit in units {
        let recorded = recorded(&previous.files, unit);
        let outcome = match apply_unit(root, unit, content, &recorded, tracked) {
            Ok(outcome) => outcome,
            Err(error) => Outcome::Failed(error.message),
        };
        match &outcome {
            Outcome::Added | Outcome::Updated | Outcome::Unchanged => {
                files.extend(unit.files.iter().map(|f| (f.path.clone(), f.hash.clone())));
            }
            Outcome::Staged(_) => {
                files.extend(recorded);
                staged.extend(unit.incoming_files().into_iter().map(|f| (f.path, f.hash)));
            }
            Outcome::Failed(_) => files.extend(recorded),
        }
        outcomes.push(outcome);
    }
    let mut removed = Vec::new();
    let mut kept = Vec::new();
    for (path, hash) in &previous.files {
        if files.contains_key(path) || staged.contains_key(path) {
            continue;
        }
        match remove_if_unchanged(root, path, hash)? {
            Some(true) => removed.push(path.clone()),
            Some(false) => kept.push(path.clone()),
            None => {}
        }
    }
    for (path, hash) in &previous.staged {
        if !staged.contains_key(path) && !files.contains_key(path) {
            remove_if_unchanged(root, path, hash)?;
        }
    }
    Ok(Report {
        state: State {
            root: previous.root.clone(),
            project_id: previous.project_id.clone(),
            source_id: previous.source_id.clone(),
            pulled_at: previous.pulled_at.clone(),
            files,
            staged,
        },
        outcomes,
        removed,
        kept,
    })
}

/// The files the last pull wrote for this unit.
fn recorded(previous: &BTreeMap<String, String>, unit: &Unit) -> BTreeMap<String, String> {
    let prefix = format!("{}/", unit.path);
    previous
        .iter()
        .filter(|(path, _)| {
            if unit.folder {
                path.starts_with(&prefix)
            } else {
                **path == unit.path
            }
        })
        .map(|(path, hash)| (path.clone(), hash.clone()))
        .collect()
}

fn apply_unit(
    root: &Path,
    unit: &Unit,
    content: &HashMap<String, Vec<u8>>,
    recorded: &BTreeMap<String, String>,
    tracked: &BTreeSet<String>,
) -> Result<Outcome> {
    let desired: BTreeMap<String, String> = unit
        .files
        .iter()
        .map(|f| (f.path.clone(), f.hash.clone()))
        .collect();
    let local = local(root, unit)?;
    let Local::Files(current) = &local else {
        if unit.review {
            stage(root, unit, content)?;
            return Ok(Outcome::Staged(Reason::Review));
        }
        write(root, unit, content, &BTreeMap::new())?;
        return Ok(Outcome::Added);
    };
    if *current == desired {
        return Ok(Outcome::Unchanged);
    }
    let prefix = format!("{}/", unit.path);
    let reason = if unit.review {
        Some(Reason::Review)
    } else if tracked
        .iter()
        .any(|path| *path == unit.path || (unit.folder && path.starts_with(&prefix)))
    {
        Some(Reason::Tracked)
    } else if recorded.is_empty() {
        Some(Reason::Unrecorded)
    } else if current != recorded {
        Some(Reason::Changed)
    } else {
        None
    };
    if let Some(reason) = reason {
        stage(root, unit, content)?;
        return Ok(Outcome::Staged(reason));
    }
    write(root, unit, content, current)?;
    Ok(Outcome::Updated)
}

fn local(root: &Path, unit: &Unit) -> Result<Local> {
    let path = root.join(&unit.path);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Local::Missing),
        Err(error) => {
            return Err(Error::failed(format!(
                "Can't read {}: {error}",
                display(&path)
            )))
        }
    };
    let blocked = || {
        Error::failed(format!(
            "{} is a symlink or not a {}, so thencee left it alone",
            unit.path,
            if unit.folder { "folder" } else { "file" }
        ))
    };
    if metadata.file_type().is_symlink() {
        return Err(blocked());
    }
    if unit.folder {
        if !metadata.is_dir() {
            return Err(blocked());
        }
        let hashes = files::folder_hashes(&path)?;
        return Ok(Local::Files(
            hashes
                .into_iter()
                .map(|(relative, hash)| (format!("{}/{relative}", unit.path), hash))
                .collect(),
        ));
    }
    if !metadata.is_file() {
        return Err(blocked());
    }
    let bytes = fs::read(&path)
        .map_err(|error| Error::failed(format!("Can't read {}: {error}", display(&path))))?;
    Ok(Local::Files(BTreeMap::from([(
        unit.path.clone(),
        digest(&bytes),
    )])))
}

fn bytes<'a>(content: &'a HashMap<String, Vec<u8>>, file: &Target) -> Result<&'a [u8]> {
    content
        .get(&file.hash)
        .map(Vec::as_slice)
        .ok_or_else(|| Error::failed(format!("Missing content for {}", file.path)))
}

/// Writes the unit. For a folder, files the last pull wrote that the new
/// version no longer has are removed; `current` holds exactly those.
fn write(
    root: &Path,
    unit: &Unit,
    content: &HashMap<String, Vec<u8>>,
    current: &BTreeMap<String, String>,
) -> Result<()> {
    for file in &unit.files {
        if current.get(&file.path) != Some(&file.hash) {
            files::write_file(
                root,
                &root.join(&file.path),
                bytes(content, file)?,
                file.executable,
            )?;
        }
    }
    for path in current.keys() {
        if !unit.files.iter().any(|file| file.path == *path) {
            let path = root.join(path);
            files::check_existing_directory(root, path.parent().ok_or("Missing parent folder")?)?;
            fs::remove_file(&path).map_err(|error| {
                Error::failed(format!("Can't remove {}: {error}", display(&path)))
            })?;
            prune(root, &path);
        }
    }
    Ok(())
}

/// Writes the incoming version where `Unit::incoming` says, replacing an
/// earlier staged copy.
fn stage(root: &Path, unit: &Unit, content: &HashMap<String, Vec<u8>>) -> Result<()> {
    let incoming = root.join(unit.incoming());
    if unit.folder && incoming.exists() {
        files::check_existing_directory(root, &incoming)?;
        fs::remove_dir_all(&incoming).map_err(|error| {
            Error::failed(format!("Can't replace {}: {error}", display(&incoming)))
        })?;
    }
    for file in unit.incoming_files() {
        files::write_file(
            root,
            &root.join(&file.path),
            bytes(content, &file)?,
            file.executable,
        )?;
    }
    Ok(())
}

/// Removes a recorded file that is unchanged. Returns `None` when it's already
/// gone, `Some(true)` when removed and `Some(false)` when it changed and stays.
fn remove_if_unchanged(root: &Path, relative: &str, hash: &str) -> Result<Option<bool>> {
    let path = root.join(relative);
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => return Ok(Some(false)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(Error::failed(format!(
                "Can't read {}: {error}",
                display(&path)
            )))
        }
    }
    let parent = path.parent().ok_or("Missing parent folder")?;
    if files::check_existing_directory(root, parent).is_err() {
        return Ok(Some(false));
    }
    let bytes = fs::read(&path)
        .map_err(|error| Error::failed(format!("Can't read {}: {error}", display(&path))))?;
    if digest(&bytes) != hash {
        return Ok(Some(false));
    }
    fs::remove_file(&path)
        .map_err(|error| Error::failed(format!("Can't remove {}: {error}", display(&path))))?;
    prune(root, &path);
    Ok(Some(true))
}

/// Removes folders left empty above a removed file, up to the checkout.
fn prune(root: &Path, removed: &Path) {
    let mut folder = removed.parent();
    while let Some(current) = folder {
        if current == root || !current.starts_with(root) || fs::remove_dir(current).is_err() {
            break;
        }
        folder = current.parent();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Kind;

    fn file_unit(path: &str, body: &[u8]) -> (Unit, HashMap<String, Vec<u8>>) {
        let hash = digest(body);
        let unit = Unit {
            kind: Kind::Memory,
            resource_id: Some("r".into()),
            title: path.into(),
            path: path.into(),
            folder: false,
            files: vec![Target {
                path: path.into(),
                hash: hash.clone(),
                executable: false,
            }],
            review: false,
        };
        (unit, HashMap::from([(hash, body.to_vec())]))
    }

    fn run(
        root: &Path,
        units: &[Unit],
        content: &HashMap<String, Vec<u8>>,
        previous: &State,
    ) -> Report {
        apply(root, units, content, previous, &BTreeSet::new()).unwrap()
    }

    #[test]
    fn writes_updates_and_keeps_local_edits() {
        let root = tempfile::tempdir().unwrap();
        let path = ".thencee/memory/a.md";
        let (first, content) = file_unit(path, b"one");
        let report = run(
            root.path(),
            std::slice::from_ref(&first),
            &content,
            &State::default(),
        );
        assert_eq!(report.outcomes, [Outcome::Added]);
        assert_eq!(fs::read(root.path().join(path)).unwrap(), b"one");

        // An unchanged file takes the new version.
        let (second, content) = file_unit(path, b"two");
        let report = run(
            root.path(),
            std::slice::from_ref(&second),
            &content,
            &report.state,
        );
        assert_eq!(report.outcomes, [Outcome::Updated]);
        assert_eq!(fs::read(root.path().join(path)).unwrap(), b"two");

        // A local edit stays, and the incoming version waits beside it.
        fs::write(root.path().join(path), "mine").unwrap();
        let (third, content) = file_unit(path, b"three");
        let report = run(
            root.path(),
            std::slice::from_ref(&third),
            &content,
            &report.state,
        );
        assert_eq!(report.outcomes, [Outcome::Staged(Reason::Changed)]);
        assert_eq!(fs::read(root.path().join(path)).unwrap(), b"mine");
        assert_eq!(
            fs::read(root.path().join(format!("{path}.incoming"))).unwrap(),
            b"three"
        );
        // The record still holds what thencee wrote, so the edit stays visible next time.
        assert_eq!(report.state.files[path], digest(b"two"));

        // Once the edit matches the incoming version, the staged copy goes away.
        fs::write(root.path().join(path), "three").unwrap();
        let report = run(
            root.path(),
            std::slice::from_ref(&third),
            &content,
            &report.state,
        );
        assert_eq!(report.outcomes, [Outcome::Unchanged]);
        assert!(!root.path().join(format!("{path}.incoming")).exists());
    }

    #[test]
    fn never_overwrites_unrecorded_or_tracked_files() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("AGENTS.md"), "local").unwrap();
        let (unit, content) = file_unit("AGENTS.md", b"shared");
        let report = run(
            root.path(),
            std::slice::from_ref(&unit),
            &content,
            &State::default(),
        );
        assert_eq!(report.outcomes, [Outcome::Staged(Reason::Unrecorded)]);
        assert_eq!(fs::read(root.path().join("AGENTS.md")).unwrap(), b"local");
        assert!(report.state.files.is_empty());

        let previous = State {
            files: BTreeMap::from([("AGENTS.md".to_owned(), digest(b"local"))]),
            ..State::default()
        };
        let tracked = BTreeSet::from(["AGENTS.md".to_owned()]);
        let report = apply(root.path(), &[unit], &content, &previous, &tracked).unwrap();
        assert_eq!(report.outcomes, [Outcome::Staged(Reason::Tracked)]);
        assert_eq!(fs::read(root.path().join("AGENTS.md")).unwrap(), b"local");
    }

    #[test]
    fn review_units_are_only_staged() {
        let root = tempfile::tempdir().unwrap();
        let (mut unit, content) = file_unit("CLAUDE.md", b"reviewed later");
        unit.review = true;
        let report = run(root.path(), &[unit], &content, &State::default());
        assert_eq!(report.outcomes, [Outcome::Staged(Reason::Review)]);
        assert!(!root.path().join("CLAUDE.md").exists());
        assert!(root.path().join("CLAUDE.md.incoming").exists());
    }

    #[test]
    fn removes_unshared_files_unless_changed() {
        let root = tempfile::tempdir().unwrap();
        let (a, content_a) = file_unit(".thencee/memory/x/a.md", b"a");
        let (b, content_b) = file_unit(".thencee/memory/b.md", b"b");
        let content: HashMap<_, _> = content_a.into_iter().chain(content_b).collect();
        let report = run(root.path(), &[a, b], &content, &State::default());
        fs::write(root.path().join(".thencee/memory/b.md"), "edited").unwrap();
        let report = run(root.path(), &[], &content, &report.state);
        assert_eq!(report.removed, [".thencee/memory/x/a.md"]);
        assert_eq!(report.kept, [".thencee/memory/b.md"]);
        assert!(!root.path().join(".thencee/memory/x").exists());
        assert!(root.path().join(".thencee/memory/b.md").exists());
        assert!(report.state.files.is_empty());
    }

    #[test]
    fn folders_update_as_a_unit() {
        let root = tempfile::tempdir().unwrap();
        let unit = |files: &[(&str, &[u8])]| {
            let targets = files
                .iter()
                .map(|(path, body)| Target {
                    path: format!(".claude/skills/review/{path}"),
                    hash: digest(body),
                    executable: false,
                })
                .collect();
            let content = files
                .iter()
                .map(|(_, body)| (digest(body), body.to_vec()))
                .collect::<HashMap<_, _>>();
            (
                Unit {
                    kind: Kind::Skill,
                    resource_id: Some("s".into()),
                    title: "review".into(),
                    path: ".claude/skills/review".into(),
                    folder: true,
                    files: targets,
                    review: false,
                },
                content,
            )
        };
        let (first, content) = unit(&[("SKILL.md", b"v1"), ("old.md", b"old")]);
        let report = run(root.path(), &[first], &content, &State::default());
        assert_eq!(report.outcomes, [Outcome::Added]);

        let (second, content) = unit(&[("SKILL.md", b"v2")]);
        let report = run(
            root.path(),
            std::slice::from_ref(&second),
            &content,
            &report.state,
        );
        assert_eq!(report.outcomes, [Outcome::Updated]);
        assert!(!root.path().join(".claude/skills/review/old.md").exists());

        fs::write(root.path().join(".claude/skills/review/notes.md"), "mine").unwrap();
        let (third, content) = unit(&[("SKILL.md", b"v3")]);
        let report = run(root.path(), &[third], &content, &report.state);
        assert_eq!(report.outcomes, [Outcome::Staged(Reason::Changed)]);
        assert_eq!(
            fs::read(root.path().join(".thencee/incoming/skills/review/SKILL.md")).unwrap(),
            b"v3"
        );
        assert_eq!(
            fs::read(root.path().join(".claude/skills/review/SKILL.md")).unwrap(),
            b"v2"
        );
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_destinations_are_left_alone() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join(".thencee")).unwrap();
        std::os::unix::fs::symlink(outside.path(), root.path().join(".thencee/memory")).unwrap();
        let (unit, content) = file_unit(".thencee/memory/a.md", b"a");
        let report = run(root.path(), &[unit], &content, &State::default());
        assert!(matches!(report.outcomes[0], Outcome::Failed(_)));
        assert!(fs::read_dir(outside.path()).unwrap().next().is_none());
    }
}
