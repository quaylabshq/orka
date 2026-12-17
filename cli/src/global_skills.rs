//! Shared skills have one install per user. A checkout's Git record must
//! never authorize a write to the home folder. Reuse the puller's conflict,
//! deletion and interrupted-write handling with a private record instead.

use crate::{
    apply::{self, Outcome, Report, State},
    error::{Error, Result},
    exclude::{self, Lock},
    files, git,
    layout::{self, Unit, SKILL_FOLDERS},
    paths,
};
use serde_json::json;
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
};

pub struct Store {
    pub home: PathBuf,
    pub previous: State,
    path: PathBuf,
    _lock: Lock,
}

// Serialize snapshots of a project across checkouts. A slow response must
// never overwrite a newer pull. The lock shared with the desktop is separate
// so no network request or approval prompt holds it.
pub fn hold_feed(project: &str) -> Result<Lock> {
    let key = files::digest(project.as_bytes());
    lock(&format!("feed-{key}.lock"))
}

fn lock(name: &str) -> Result<Lock> {
    let root = paths::state_root()?;
    files::safe_directory(&paths::home()?, &root)?;
    let path = root.join(name);
    if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
        return Err("Global skill locks must be regular files.".into());
    }
    Lock::on(
        &path,
        exclude::WAIT,
        false,
        "Another command is updating global skills.",
    )?
    .ok_or_else(|| Error::failed("Global skills need a file system that supports locking."))
}

// Even a damaged private record must not turn a deletion into a write
// elsewhere in the user's home.
fn validate(state: &State) -> Result<()> {
    let check = |path: &String| -> Result<()> {
        files::safe_relative(path)?;
        if SKILL_FOLDERS
            .iter()
            .copied()
            .chain([layout::INCOMING_SKILLS])
            .any(|base| {
                path.strip_prefix(base)
                    .and_then(|rest| rest.strip_prefix('/'))
                    .is_some_and(|rest| !rest.is_empty() && !rest.starts_with('.'))
            })
        {
            Ok(())
        } else {
            Err("Unsafe path in the global skills record.".into())
        }
    };
    state
        .files
        .keys()
        .chain(state.staged.keys())
        .chain(state.items.keys())
        .try_for_each(check)?;
    if let Some(pending) = &state.pending {
        pending
            .files
            .keys()
            .chain(pending.staged.keys())
            .chain(pending.items.keys())
            .chain(pending.taken.keys())
            .try_for_each(check)?;
    }
    Ok(())
}

impl Store {
    pub fn open(server: &str, account: &str, project: &str) -> Result<Self> {
        let home = paths::home()?;
        let key = files::digest(json!([server, account]).to_string().as_bytes());
        let path = paths::state_root()?.join(format!("skills-{key}.json"));
        let lock = lock("skills.lock")?;
        if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
            return Err("Global skill records must be regular files.".into());
        }
        let previous = paths::read_json::<State>(&path)?
            .filter(|state| state.root == home.to_string_lossy())
            .unwrap_or_default();
        validate(&previous)?;
        let previous = previous
            .settled(|path, hash| {
                apply::compare(&home, path, hash).unwrap_or(apply::Found::Different)
            })
            .for_project(project);
        Ok(Self {
            home,
            previous,
            path,
            _lock: lock,
        })
    }

    // Check project ownership before writing either pull record.
    pub fn check_project(&self, units: &[Unit], deleted: &BTreeSet<String>) -> Result<()> {
        let previous = &self.previous;
        if let Some(id) = units
            .iter()
            .filter_map(|unit| unit.resource_id.as_deref())
            .chain(deleted.iter().map(String::as_str))
            .find(|id| previous.project_of(id) != previous.project_id)
        {
            return Err(Error::failed(format!("Resource {id} is already recorded for another project. Its global skill was left unchanged.")));
        }
        Ok(())
    }

    pub fn apply(
        &self,
        units: &mut [Unit],
        content: &HashMap<String, Vec<u8>>,
        deleted: &BTreeSet<String>,
        authored: Option<(&Path, &Path)>,
        warnings: &mut Vec<String>,
    ) -> Result<Report> {
        let home = &self.home;
        let previous = &self.previous;
        let tracked = if home.join(".git").exists() {
            git::tracked(
                home,
                &BTreeSet::from([
                    SKILL_FOLDERS[0].into(),
                    SKILL_FOLDERS[1].into(),
                    layout::INCOMING_SKILLS.into(),
                ]),
            )?
        } else {
            BTreeSet::new()
        };
        for unit in units.iter_mut() {
            select(home, unit)?;
        }
        // A new item may take over a deleted or renamed item's place,
        // never another live source's place, even within the same project.
        for unit in units.iter() {
            if let Some(id) = previous.items.get(&unit.path) {
                if unit.resource_id.as_ref() != Some(id)
                    && previous.project_of(id) == previous.project_id
                    && !deleted.contains(id)
                    && !units.iter().any(|u| u.resource_id.as_ref() == Some(id))
                {
                    return Err(Error::failed(format!(
                        "Another source already uses ~/{}.",
                        unit.path
                    )));
                }
            }
        }
        if let (Some((root, source)), [unit]) = (authored, &*units) {
            if !previous.items.contains_key(&unit.path)
                && !tracked
                    .iter()
                    .any(|path| Path::new(path).starts_with(&unit.path))
            {
                promote(root, source, &home.join(&unit.path), unit)?;
            }
        }
        let decisions = apply::decide(home, units, content, previous, &tracked);
        let mut before = previous.clone();
        before.root = home.to_string_lossy().into_owned();
        before.pending = Some(decisions.pending.clone());
        paths::write_json(&self.path, &before)?;
        let mut report =
            apply::apply(home, units, content, previous, decisions, &tracked, deleted)?;
        report.state.root = before.root;
        report.state.pulled_at = crate::commands::now();
        for (unit, outcome) in units.iter().zip(&report.outcomes) {
            if matches!(
                outcome,
                Outcome::Added | Outcome::Updated | Outcome::Unchanged
            ) {
                if let Err(error) = link(home, &unit.path, true) {
                    warnings.push(error.message);
                }
            }
        }
        for deleted in previous
            .items
            .keys()
            .filter(|path| !report.state.items.contains_key(*path))
        {
            if !home.join(deleted).join("SKILL.md").exists() {
                if let Err(error) = link(home, deleted, false) {
                    warnings.push(error.message);
                }
            }
        }
        Ok(report)
    }

    pub fn save(&self, report: &Report) -> Result<()> {
        paths::write_json(&self.path, &report.state)
    }
}

// Move the exact folder the author just published if it is untracked. The
// installer sees the result as user-owned, so a deletion can't remove it.
fn promote(root: &Path, source: &Path, target: &Path, unit: &Unit) -> Result<()> {
    if !source.starts_with(root) || fs::symlink_metadata(target).is_ok() {
        return Ok(());
    }
    files::check_existing_directory(root, source)?;
    let relative = files::portable_relative(source.strip_prefix(root).map_err(|e| e.to_string())?)?;
    if !git::tracked(root, &BTreeSet::from([relative]))?.is_empty() {
        return Ok(());
    }
    let current = files::directory(source)?;
    if current.len() == unit.files.len()
        && current.iter().zip(&unit.files).all(|(here, shared)| {
            here.entry["path"] == shared.path[unit.path.len() + 1..]
                && here.entry["hash"] == shared.hash
                && here.entry["executable"] == shared.executable
        })
    {
        fs::rename(source, target).map_err(|error| {
            Error::failed(format!(
                "Couldn't move your skill to {}: {error}",
                paths::display(target)
            ))
        })?;
    }
    Ok(())
}

// A real package already in the other global folder takes precedence over
// creating a second one. Never follow an arbitrary link as a destination.
fn select(home: &Path, unit: &mut Unit) -> Result<()> {
    let primary = home.join(SKILL_FOLDERS[0]);
    files::safe_directory(home, &primary)?;
    let path = home.join(&unit.path);
    let secondary = layout::claude_home()?.join("skills");
    if secondary != home.join(SKILL_FOLDERS[1]) || !secondary.is_dir() {
        return Ok(());
    }
    files::check_existing_directory(home, &secondary)?;
    let alternate = secondary.join(&unit.title);
    if fs::symlink_metadata(&alternate).is_ok_and(|m| m.is_dir())
        && (fs::symlink_metadata(&path).is_err()
            || fs::read_link(&path).is_ok_and(|to| to == alternate))
    {
        let canonical = format!("{}/{}", SKILL_FOLDERS[1], unit.title);
        for file in &mut unit.files {
            file.path.replace_range(..unit.path.len(), &canonical);
        }
        unit.path = canonical;
    }
    Ok(())
}

// Some tools read only their own global folder. Link to the single package,
// never through a link in a parent, and preserve any existing destination.
fn link(home: &Path, relative: &str, create: bool) -> Result<()> {
    let target = home.join(files::safe_relative(relative)?);
    let primary = home.join(SKILL_FOLDERS[0]);
    let config = layout::claude_home()?;
    let parent = if target.parent() == Some(&primary) {
        if !config.is_absolute() || !config.is_dir() {
            return Ok(());
        }
        config.join("skills")
    } else if target.parent() == Some(home.join(SKILL_FOLDERS[1]).as_path()) {
        primary
    } else {
        return Err("Unexpected global skill path".into());
    };
    if Some(parent.as_path()) == target.parent() || (!create && !parent.exists()) {
        return Ok(());
    }
    let base = if parent.starts_with(home) {
        home
    } else {
        if paths::canonical(&config).ok().as_ref() != Some(&config) {
            return Err("The configured skills folder must use a direct path.".into());
        }
        &config
    };
    files::safe_directory(base, &parent)?;
    let alias = parent.join(target.file_name().ok_or("Missing skill name")?);
    if fs::read_link(&alias).is_ok_and(|to| to == target) {
        if !create {
            #[cfg(unix)]
            paths::remove_file(&alias)?;
            #[cfg(windows)]
            fs::remove_dir(&alias).map_err(|error| error.to_string())?;
        }
        return Ok(());
    }
    if create {
        files::check_existing_directory(home, &target)?;
        #[cfg(unix)]
        let result = std::os::unix::fs::symlink(target, &alias);
        #[cfg(windows)]
        let result = std::os::windows::fs::symlink_dir(target, &alias);
        result.map_err(|error| {
            Error::failed(format!(
                "Couldn't link the global skill at {}: {error}",
                paths::display(&alias)
            ))
        })?;
    }
    Ok(())
}

/// Merge the user-facing results, keeping global paths distinct from any
/// old checkout copies removed by the same pull.
pub fn append(report: &mut Report, global: Report) {
    let shown = |path: String| format!("~/{path}");
    report.outcomes.extend(global.outcomes);
    report.removed.extend(global.removed.into_iter().map(shown));
    report.absent.extend(global.absent.into_iter().map(shown));
    report.yours.extend(global.yours.into_iter().map(shown));
    report
        .yours_before
        .extend(global.yours_before.into_iter().map(shown));
    report
        .kept
        .extend(global.kept.into_iter().map(|kept| apply::Kept {
            paths: kept.paths.into_iter().map(shown).collect(),
            file: shown(kept.file),
            reason: kept.reason,
        }));
}
