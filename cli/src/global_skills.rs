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

pub fn hold_skills() -> Result<Lock> {
    lock("skills.lock")
}

fn record(server: &str, account: &str) -> Result<PathBuf> {
    Ok(orka_sync::skill_installation::receiver_record(
        &paths::home()?,
        server,
        account,
    ))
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
        .chain(state.skill_users.keys())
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
    pub fn for_share(server: &str, account: &str, project: &str) -> Result<Option<Self>> {
        if let Err(error) = fs::symlink_metadata(record(server, account)?) {
            if error.kind() == std::io::ErrorKind::NotFound {
                return Ok(None);
            }
        }
        Self::open(server, account, project).map(Some)
    }

    pub fn open(server: &str, account: &str, project: &str) -> Result<Self> {
        let home = paths::home()?;
        let path = record(server, account)?;
        let lock = hold_skills()?;
        if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
            return Err("Global skill records must be regular files.".into());
        }
        let previous = paths::read_json::<State>(&path)?
            .filter(|state| state.root == home.to_string_lossy())
            .unwrap_or_default();
        validate(&previous)?;
        let mut previous = previous
            .settled(|path, hash| {
                apply::compare(&home, path, hash).unwrap_or(apply::Found::Different)
            })
            .for_project(project);
        // Older records and interrupted installations have one primary owner.
        for (path, id) in &previous.items {
            previous
                .skill_users
                .entry(path.clone())
                .or_default()
                .insert(id.clone());
        }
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

    /// Only a live installation recorded for this project can replace its
    /// tracked copy. A matching personal folder or incoming version cannot.
    pub fn installed_skill(&self, unit: &Unit, server: &str, account: &str) -> Result<PathBuf> {
        let id = unit.resource_id.as_deref().ok_or("Missing skill ID")?;
        let mut places = SKILL_FOLDERS
            .iter()
            .map(|folder| format!("{folder}/{}", unit.title))
            .filter(|path| {
                self.previous
                    .skill_users
                    .get(path)
                    .is_some_and(|users| users.contains(id))
            });
        let path = places.next().ok_or(
            "Pull this skill first. A matching personal skill alone cannot replace the tracked copy.",
        )?;
        if self.previous.project_of(id) != self.previous.project_id
            || places.next().is_some()
            || !self.previous.items.contains_key(&path)
            || self.previous.staged_items.values().any(|owner| owner == id)
            || !fs::symlink_metadata(self.home.join(unit.incoming()))
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            return Err("Resolve the conflicting skill and pull again before moving it.".into());
        }
        let target = self.home.join(&path);
        files::check_existing_directory(&self.home, &target)?;
        if self.previous.skill_users[&path]
            .iter()
            .any(|other| other != id)
        {
            return Err(orka_sync::skill_move::MULTIPLE_SOURCES.into());
        }
        // Another linked checkout can use the native engine. Its receipt can
        // veto the move but never replaces the local proof of installation.
        let home = self.home.canonicalize().map_err(|e| e.to_string())?;
        let record = orka_sync::skill_installation::native_record(&home, &home.join(&path));
        match fs::symlink_metadata(&record) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Ok(meta) if meta.is_file() => {
                let source = orka_sync::skill_installation::source(
                    &serde_json::json!(server),
                    &serde_json::json!(account),
                    id,
                );
                let native = paths::read_json::<serde_json::Value>(&record)?
                    .ok_or("Cannot verify the native skill record.")?;
                if native["sources"] != serde_json::json!([source]) {
                    return Err(orka_sync::skill_move::MULTIPLE_SOURCES.into());
                }
            }
            _ => return Err("Cannot verify the native skill record.".into()),
        }
        link(&self.home, &path, Link::Require)?;
        Ok(target)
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
        let mut previous = self.previous.clone();
        for unit in units.iter_mut() {
            select(home, unit)?;
        }
        let canonical = home.canonicalize().map_err(|e| e.to_string())?;
        let mut native = BTreeSet::new();
        for path in previous
            .items
            .keys()
            .chain(units.iter().map(|unit| &unit.path))
        {
            let record =
                orka_sync::skill_installation::native_record(&canonical, &canonical.join(path));
            match fs::symlink_metadata(record) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Ok(m) if m.is_file() => {
                    native.insert(path.clone());
                }
                _ => return Err("Cannot verify the native skill record.".into()),
            }
        }
        // A native installation in a separate checkout can still use these
        // files. Relinquish write authority while retaining their provenance.
        previous
            .files
            .retain(|file, _| !native.iter().any(|path| Path::new(file).starts_with(path)));
        for unit in units.iter_mut() {
            unit.review |= native.contains(&unit.path);
            if let Err(error) = link(home, &unit.path, Link::Check) {
                unit.review = true;
                warnings.push(error.message);
            }
        }
        let tracked = tracked_files(home, units, &previous)?;
        // If a primary owner leaves a shared path, transfer its record
        // before the generic installer's cleanup chooses what to remove.
        for (path, users) in &mut previous.skill_users {
            users.retain(|id| {
                !deleted.contains(id)
                    && !units
                        .iter()
                        .any(|unit| unit.resource_id.as_ref() == Some(id) && unit.path != *path)
            });
            if let (Some(owner), Some(remaining)) = (previous.items.get_mut(path), users.first()) {
                if !users.contains(owner) {
                    owner.clone_from(remaining);
                }
            }
        }
        if let (Some((root, source)), [unit]) = (authored, &*units) {
            if !unit.review
                && !previous.items.contains_key(&unit.path)
                && !tracked
                    .iter()
                    .any(|path| Path::new(path).starts_with(&unit.path))
            {
                promote(root, source, home, unit)?;
            }
        }
        let decisions = apply::decide(home, units, content, &previous, &tracked);
        let mut before = previous.clone();
        before.root = home.to_string_lossy().into_owned();
        before.pending = Some(decisions.pending.clone());
        paths::write_json(&self.path, &before)?;
        let mut report = apply::apply(
            home, units, content, &previous, decisions, &tracked, deleted,
        )?;
        report.state.root = before.root;
        report.state.pulled_at = crate::commands::now();
        // A native reference keeps the files after this receiver drops its claim.
        report
            .state
            .items
            .retain(|path, id| !(native.contains(path) && deleted.contains(id)));
        report
            .state
            .skill_users
            .retain(|path, users| report.state.items.contains_key(path) && !users.is_empty());
        for (unit, outcome) in units.iter().zip(&mut report.outcomes) {
            if matches!(
                outcome,
                Outcome::Added | Outcome::Updated | Outcome::Unchanged
            ) {
                if let Some(id) = &unit.resource_id {
                    if native.contains(&unit.path) {
                        report
                            .state
                            .items
                            .entry(unit.path.clone())
                            .or_insert_with(|| id.clone());
                    }
                    if report.state.items.contains_key(&unit.path) {
                        report
                            .state
                            .skill_users
                            .entry(unit.path.clone())
                            .or_default()
                            .insert(id.clone());
                    }
                }
                if let Err(error) = link(home, &unit.path, Link::Create) {
                    *outcome = Outcome::Failed(error.message);
                }
            }
        }
        for deleted in previous
            .items
            .keys()
            .filter(|path| !report.state.items.contains_key(*path))
        {
            if !home.join(deleted).join("SKILL.md").exists() {
                if let Err(error) = link(home, deleted, Link::Remove) {
                    warnings.push(error.message);
                }
            }
        }
        // Keep receipts when another checkout legitimately removes a skill.
        // They prove the global record survived, without granting write access.
        let mut sources = report
            .state
            .skill_sources
            .remove(&previous.project_id)
            .unwrap_or_default();
        let ours = |id: &&String| report.state.project_of(id) == previous.project_id;
        sources.installed.extend(
            report
                .state
                .skill_users
                .values()
                .flatten()
                .filter(ours)
                .cloned(),
        );
        sources
            .staged
            .extend(report.state.staged_items.values().filter(ours).cloned());
        if !sources.installed.is_empty() || !sources.staged.is_empty() {
            report
                .state
                .skill_sources
                .insert(previous.project_id.clone(), sources);
        }
        Ok(report)
    }

    pub fn save(&self, report: &Report) -> Result<()> {
        paths::write_json(&self.path, &report.state)
    }
}

// Move the exact folder the author just published if it is untracked. The
// installer sees the result as user-owned, so a deletion can't remove it.
fn promote(root: &Path, source: &Path, home: &Path, unit: &Unit) -> Result<()> {
    let target = &home.join(&unit.path);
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
        // Confirm that the other provider can use the package before
        // removing the author's working path, even on systems without links.
        let reserved = link(home, &unit.path, Link::Reserve)?;
        if let Err(error) = fs::rename(source, target) {
            if reserved && !target.exists() {
                link(home, &unit.path, Link::Remove)?;
            }
            return Err(Error::failed(format!(
                "Couldn't move your skill to {}: {error}",
                paths::display(target)
            )));
        }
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

// Dotfiles repositories may start at home, a provider directory, or a
// skills directory. Find the nearest one even for a deleted tracked entry.
fn tracked_at(base: &Path, path: &Path) -> Result<BTreeSet<PathBuf>> {
    let parent = path
        .ancestors()
        .skip(1)
        .find(|dir| dir.exists())
        .ok_or("Missing skill parent")?;
    files::check_existing_directory(base, parent)?;
    let Some(repo) = git::checkout_root(parent, None)? else {
        return Ok(BTreeSet::new());
    };
    let relative = files::portable_relative(path.strip_prefix(&repo).map_err(|e| e.to_string())?)?;
    Ok(git::tracked(&repo, &BTreeSet::from([relative]))?
        .into_iter()
        .map(|file| repo.join(file))
        .collect())
}

fn tracked_files(home: &Path, units: &[Unit], previous: &State) -> Result<BTreeSet<String>> {
    let places: BTreeSet<_> = units
        .iter()
        .flat_map(|unit| [unit.path.clone(), unit.incoming()])
        .chain(previous.items.keys().cloned())
        .chain(previous.staged.keys().cloned())
        .collect();
    tracked_packages(home, places)
}

pub fn tracked_mirrors(root: &Path, previous: &State) -> Result<BTreeSet<String>> {
    let places = previous
        .items
        .keys()
        .filter(|path| {
            SKILL_FOLDERS
                .iter()
                .any(|folder| Path::new(path).parent() == Some(Path::new(folder)))
        })
        .cloned();
    tracked_packages(root, places)
}

fn tracked_packages(
    home: &Path,
    places: impl IntoIterator<Item = String>,
) -> Result<BTreeSet<String>> {
    let mut tracked = BTreeSet::new();
    for place in places {
        let package = files::safe_relative(&place)?;
        for file in tracked_at(home, &home.join(package))? {
            tracked.insert(files::portable_relative(
                file.strip_prefix(home).map_err(|e| e.to_string())?,
            )?);
        }
    }
    Ok(tracked)
}

#[derive(PartialEq)]
enum Link {
    Require,
    Check,
    Reserve,
    Create,
    Remove,
}

// Some tools read only their own global folder. Link to the single package,
// never through a link in a parent, and preserve any existing destination.
fn link(home: &Path, relative: &str, action: Link) -> Result<bool> {
    let target = home.join(files::safe_relative(relative)?);
    let primary = home.join(SKILL_FOLDERS[0]);
    let config = layout::claude_home()?;
    let parent = if target.parent() == Some(&primary) {
        if !config.is_absolute() || !config.is_dir() {
            return Ok(false);
        }
        config.join("skills")
    } else if target.parent() == Some(home.join(SKILL_FOLDERS[1]).as_path()) {
        primary
    } else {
        return Err("Unexpected global skill path".into());
    };
    if Some(parent.as_path()) == target.parent() || (action == Link::Remove && !parent.exists()) {
        return Ok(false);
    }
    let base = if parent.starts_with(home) {
        home
    } else {
        if paths::canonical(&config).ok().as_ref() != Some(&config) {
            return Err("The configured skills folder must use a direct path.".into());
        }
        &config
    };
    if action == Link::Require {
        files::check_existing_directory(base, &parent)?;
    } else {
        files::safe_directory(base, &parent)?;
    }
    let alias = parent.join(target.file_name().ok_or("Missing skill name")?);
    let matches = fs::read_link(&alias).is_ok_and(|to| to == target);
    if matches && action != Link::Remove {
        return Ok(false);
    }
    if action == Link::Require {
        return Err("The global skill link changed. Check the folder and pull again.".into());
    }
    if !tracked_at(base, &alias)?.is_empty() {
        return Err(Error::failed(format!(
            "Git tracks {}. The existing path was preserved.",
            paths::display(&alias)
        )));
    }
    if action == Link::Remove {
        if matches {
            #[cfg(unix)]
            paths::remove_file(&alias)?;
            #[cfg(windows)]
            fs::remove_dir(&alias).map_err(|error| error.to_string())?;
        }
        return Ok(false);
    }
    if fs::symlink_metadata(&alias).is_ok() {
        return Err(Error::failed(format!(
            "Another global skill uses {}. The existing path was preserved.",
            paths::display(&alias)
        )));
    }
    if action == Link::Check {
        return Ok(false);
    }
    let directory = if action == Link::Reserve {
        target.parent().ok_or("Missing skills directory")?
    } else {
        &target
    };
    files::check_existing_directory(home, directory)?;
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
    Ok(true)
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
