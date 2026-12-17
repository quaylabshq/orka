//! A shared skill has one writable directory. Project bindings select which
//! global directories a scan can see. Discovery alone never selects a skill.
use crate::{
    db::{self, Result},
    global_skills, indexer, native, packages,
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

fn home() -> Result<PathBuf> {
    db::home()?.canonicalize().map_err(|e| e.to_string())
}

fn shared_root() -> Result<PathBuf> {
    Ok(home()?.join(".agents/skills"))
}

fn name(resource: &Value) -> Result<&str> {
    let name = resource["logicalPath"]
        .as_str()
        .ok_or("Missing skill path")?;
    if packages::safe_relative(name)?.components().count() != 1
        || name.starts_with('.')
        || name.contains('/')
    {
        return Err("Skill must have a single visible folder name".into());
    }
    Ok(name)
}

/// A persisted selection may be nested in a configured global skills folder.
/// Recheck the root on each use, including after a configuration change.
pub(crate) fn validate_path(path: &Path) -> Result<()> {
    let home = home()?;
    let shared = shared_root()?;
    if path != shared && path.starts_with(&shared) {
        return packages::check_existing_directory(&home, path);
    }
    for (_, root) in global_skills::roots()? {
        let Some(parent) = root.parent() else {
            continue;
        };
        if !parent.is_absolute() || !fs::symlink_metadata(parent).is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let base = parent.canonicalize().map_err(|e| e.to_string())?;
        let root = base.join(root.file_name().ok_or("Missing skill folder")?);
        if path != root && path.starts_with(&root) {
            return packages::check_existing_directory(&base, path);
        }
    }
    Err("The selected global skill is no longer in a configured skills folder".into())
}

pub(crate) fn selected(binding: &Value, resource: &Value) -> Result<Option<PathBuf>> {
    let Some(raw) = binding["globalSkillPath"].as_str() else {
        return Ok(None);
    };
    let path = PathBuf::from(raw);
    if binding["globalSkillName"] != name(resource)?
        || binding["globalSkillSourceId"] != resource["sourceId"]
    {
        return Err("Global skill belongs to another repository or skill".into());
    }
    if path.try_exists().map_err(|e| e.to_string())? {
        validate_path(&path)?;
    } else if resource["deleted"] != true
        && (path != shared_root()?.join(name(resource)?) || binding["globalSkillOwned"] != true)
    {
        return Err("The selected global skill is unavailable".into());
    }
    Ok(Some(path))
}

pub(crate) fn project_paths(root: &Path, resource: &Value) -> Result<Vec<PathBuf>> {
    let name = name(resource)?;
    Ok([".agents/skills", ".claude/skills"]
        .map(|folder| root.join(folder).join(name))
        .to_vec())
}

pub(crate) fn move_candidate(project: &Value, resource: &Value) -> bool {
    resource["kind"] == "skill"
        && resource["projectId"] == project["id"]
        && resource["revision"].as_u64().is_some_and(|n| n > 0)
        && resource["deleted"] != true
        && resource["local"] != true
        && project["knowledgeRole"] != "consumer"
        && resource["access"]["mode"] != "hidden"
        && (project["role"] == "owner" || resource["access"]["mode"] == "publish")
}

/// Menu visibility is local. A sync response cannot opt files into a move.
/// Only ask Git when the global installation still has a project counterpart.
#[cfg(feature = "desktop")]
pub(crate) fn annotate_moves(projects: &[Value], bindings: &[Value], resources: &mut [Value]) {
    use std::collections::HashMap;

    let installed: BTreeSet<_> = bindings
        .iter()
        .filter(|b| b["globalSkillInstalled"] == true && b["globalSkillReadOnly"] != true)
        .filter_map(|b| Some((b["projectId"].as_str()?, b["resourceId"].as_str()?)))
        .collect();
    let mut tracked = HashMap::new();
    for resource in resources.iter_mut().filter(|r| r["kind"] == "skill") {
        resource["canMoveToGlobal"] = json!(false);
        let (Some(project_id), Some(id)) = (
            resource["projectId"].as_str(),
            resource["resourceId"].as_str(),
        ) else {
            continue;
        };
        if !installed.contains(&(project_id, id)) {
            continue;
        }
        let Some(project) = projects.iter().find(|p| p["id"] == project_id) else {
            continue;
        };
        if !move_candidate(project, resource) {
            continue;
        }
        let Some(source) = crate::sources::for_resource(project, resource) else {
            continue;
        };
        let Some(root) = source["path"].as_str().map(Path::new) else {
            continue;
        };
        let Ok(paths) = project_paths(root, resource) else {
            continue;
        };
        if !source["mergedIntoSourceId"].is_null()
            || !paths.iter().any(|path| path.join("SKILL.md").is_file())
            || !root.join(".git").exists()
        {
            continue;
        }
        let names = tracked
            .entry(root.to_owned())
            .or_insert_with(|| orka_sync::skill_move::tracked_skills(root).unwrap_or_default());
        resource["canMoveToGlobal"] =
            json!(names.contains(resource["logicalPath"].as_str().unwrap_or_default()));
    }
}

pub(crate) const BUSY: &str = "Global skills are busy. Retry sync.";

/// Sync locks are per project. Different projects and the standalone receiver
/// can reach the same global folder, so serialize the final check and write.
pub(crate) fn lock() -> Result<fs::File> {
    let home = home()?;
    let folder = home.join(".thencee");
    packages::safe_directory(&home, &folder)?;
    let path = folder.join("skills.lock");
    if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
        return Err("Unsafe global skill lock".into());
    }
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    fs2::FileExt::try_lock_exclusive(&file).map_err(|error| {
        if crate::compat::lock_is_contended(&error) {
            BUSY.to_owned()
        } else {
            error.to_string()
        }
    })?;
    Ok(file)
}

fn aliases(path: &Path, name: &str) -> Result<Vec<PathBuf>> {
    let mut roots = vec![shared_root()?];
    let other = native::claude_home()?;
    if other.is_absolute() && other.is_dir() {
        packages::check_existing_directory(&other, &other)?;
        roots.push(
            other
                .canonicalize()
                .map_err(|e| e.to_string())?
                .join("skills"),
        );
    }
    Ok(roots
        .into_iter()
        .filter(|root| !path.starts_with(root))
        .map(|root| root.join(name))
        .collect())
}

fn missing_aliases(path: &Path, name: &str) -> Result<Vec<PathBuf>> {
    let mut missing = Vec::new();
    for alias in aliases(path, name)? {
        let parent = alias.parent().ok_or("Missing skill folder")?;
        let base = if parent == shared_root()? {
            home()?
        } else {
            parent.parent().ok_or("Missing home")?.to_owned()
        };
        packages::safe_directory(&base, parent)?;
        match fs::symlink_metadata(&alias) {
            Ok(m) if m.is_symlink() && fs::read_link(&alias).is_ok_and(|p| p == path) => (),
            Ok(_) => {
                return Err(format!(
                    "Another global skill already uses {}. Existing files were preserved.",
                    alias.display()
                ))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => missing.push(alias),
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(missing)
}

pub(crate) fn current(binding: &Value, resource: &Value) -> bool {
    if resource["deleted"] == true {
        return true;
    }
    if binding["globalSkillInstalled"] != true {
        return false;
    }
    let Ok(Some(path)) = selected(binding, resource) else {
        return false;
    };
    if !path.join("SKILL.md").is_file() {
        return false;
    }
    let Ok(links) = aliases(&path, resource["logicalPath"].as_str().unwrap_or_default()) else {
        return false;
    };
    links
        .iter()
        .all(|alias| fs::read_link(alias).is_ok_and(|target| target == path))
}

fn require_untracked(path: &Path) -> Result<()> {
    if fs::symlink_metadata(path.join(".git")).is_ok() {
        return Err("This skill is a Git checkout. Existing files were preserved.".into());
    }
    let parent = path.parent().ok_or("Missing skill folder")?;
    if indexer::has_git_repository(parent) {
        crate::git_artifacts::untracked(
            parent,
            Path::new(path.file_name().ok_or("Missing skill name")?),
        )
        .map_err(String::from)?;
    }
    Ok(())
}

pub(crate) fn manifest(path: &Path) -> Result<String> {
    Ok(indexer::manifest_hash(&json!(packages::directory(path)?)))
}

// Each native engine checkout has a separate database. Keep the references
// next to their shared lock, keyed by the destination, across reconnects.
// Store only digests for the service, account and resource identities.
#[derive(Default, Serialize, Deserialize)]
struct Installation {
    directory: String,
    hash: String,
    managed: bool,
    sources: BTreeSet<String>,
}

impl Installation {
    fn source(db: &Connection, id: &str) -> Result<String> {
        Ok(orka_sync::skill_installation::source(
            &db::get(db, "config")?["apiUrl"],
            &db::get(db, "user")?,
            id,
        ))
    }

    fn file(path: &Path) -> Result<PathBuf> {
        let home = home()?;
        let directory = home.join(".thencee");
        if directory.exists() {
            packages::check_existing_directory(&home, &directory)?;
        }
        Ok(orka_sync::skill_installation::native_record(&home, path))
    }

    fn read(path: &Path) -> Result<Self> {
        let file = Self::file(path)?;
        match fs::symlink_metadata(&file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.to_string()),
            Ok(m) if !m.is_file() => Err("Unsafe global installation record".into()),
            Ok(_) => serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
                .map_err(|e| format!("Unreadable global installation record. {e}")),
        }
    }

    fn save(&self, path: &Path) -> Result<()> {
        let file = Self::file(path)?;
        if self.sources.is_empty() {
            if file.exists() {
                fs::remove_file(file).map_err(|e| e.to_string())?;
            }
            return Ok(());
        }
        db::atomic(&file, &serde_json::to_vec(self).map_err(|e| e.to_string())?)
    }
}

fn receiver_uses(db: &Connection, id: &str, path: &Path) -> Result<bool> {
    let (config, user) = (db::get(db, "config")?, db::get(db, "user")?);
    let Some((server, account)) = config["apiUrl"].as_str().zip(user.as_str()) else {
        return Ok(false);
    };
    let home = home()?;
    let Ok(relative) = path.strip_prefix(&home) else {
        return Ok(false);
    };
    let file = orka_sync::skill_installation::receiver_record(&home, server, account);
    match fs::symlink_metadata(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Ok(m) if m.is_file() => (),
        _ => return Err("Cannot verify the global skills record".into()),
    }
    let state: Value = serde_json::from_slice(&fs::read(file).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let key = packages::portable_relative(relative)?;
    Ok(state["items"][&key]
        .as_str()
        .is_some_and(|owner| owner != id)
        || state["skillUsers"][&key]
            .as_array()
            .is_some_and(|owners| owners.iter().any(|owner| owner != id)))
}

pub(crate) fn used_elsewhere(db: &Connection, id: &str, path: &Path) -> Result<bool> {
    let source = Installation::source(db, id)?;
    if Installation::read(path)?
        .sources
        .iter()
        .any(|id| id != &source)
        || receiver_uses(db, id, path)?
    {
        return Ok(true);
    }
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM bindings WHERE id<>? AND json_extract(value,'$.globalSkillPath')=?)",
        (id, path.to_str().ok_or("Invalid skill path")?), |row| row.get(0)
    ).map_err(|e|e.to_string())
}

// Retire only previously installed mirrors, the exact package this author
// published, or files saved by an explicit review. A Git checkout keeps
// authority over anything it tracks.
fn retire_mirrors(
    db: &Connection,
    root: &Path,
    resource: &Value,
    previous: &Value,
    reviewed: bool,
) -> Result<bool> {
    let published = db::rows(db,
        "SELECT value FROM drafts WHERE project=? AND json_extract(value,'$.resource.resourceId')=? AND json_extract(value,'$.status') IN ('approved','published') AND json_extract(value,'$.submission.resource.files')=?",
        &[&resource["projectId"].as_str(), &resource["resourceId"].as_str(), &resource["files"].to_string()])?;
    let mut promoted = false;
    let accepted = indexer::local_manifest_hash("skill", &previous["base"]["files"]);
    let incoming = indexer::local_manifest_hash("skill", &resource["files"]);
    for path in project_paths(root, resource)? {
        if !path.exists() {
            continue;
        }
        let bound = previous["paths"]
            .as_array()
            .and_then(|a| a.iter().position(|value| *value == json!(path)));
        let authored = published.iter().any(|draft| {
            draft["paths"]
                .as_array()
                .is_some_and(|a| a.contains(&json!(path)))
        }) || (bound.is_some()
            && previous["managed"] != true
            && previous["base"]["resourceId"] == resource["resourceId"]
            && (previous["base"]["revision"] == 0
                || previous["base"]["files"] == resource["files"]));
        if !authored && bound.is_none() {
            continue;
        }
        packages::check_existing_directory(root, &path)?;
        if require_untracked(&path).is_err() {
            continue;
        }
        let hash = manifest(&path)?;
        if (authored && hash == incoming)
            || bound.is_some_and(|i| {
                (previous["managed"] == true && (hash == accepted || hash == incoming))
                    || (reviewed && previous["guards"][i] == hash)
            })
        {
            fs::remove_dir_all(path).map_err(|e| e.to_string())?;
            promoted |= authored;
        }
    }
    Ok(promoted)
}

pub(crate) fn install(
    db: &Connection,
    root: &Path,
    resource: &Value,
    binding: &mut Value,
    previous: &Value,
    reviewed: bool,
) -> Result<Vec<PathBuf>> {
    let id = resource["resourceId"].as_str().ok_or("Missing skill")?;
    let name = name(resource)?;
    let files = resource["files"].as_array().ok_or("Missing files")?;
    let incoming = indexer::local_manifest_hash("skill", &resource["files"]);
    packages::safe_directory(&home()?, &shared_root()?)?;
    let selected = selected(binding, resource)?;
    let mut path = shared_root()?.join(name);
    if let Some(selected) = &selected {
        path = selected.clone();
    } else {
        // Reuse an earlier import's original, including a provider-specific
        // global folder, instead of making a second installation on upgrade.
        'roots: for (_, folder) in global_skills::roots()? {
            if !folder.is_dir() {
                continue;
            }
            // Match the picker’s nested packages without traversing links,
            // reading unrelated package files or indexing global skills.
            let mut entries = walkdir::WalkDir::new(&folder)
                .follow_root_links(false)
                .into_iter();
            while let Some(entry) = entries.next() {
                let Ok(entry) = entry else {
                    continue;
                };
                if !entry.file_type().is_dir() || !entry.path().join("SKILL.md").is_file() {
                    continue;
                }
                entries.skip_current_dir();
                if entry.file_name() != name {
                    continue;
                }
                packages::check_existing_directory(
                    folder.parent().ok_or("Missing home")?,
                    entry.path(),
                )?;
                let candidate = entry.path().canonicalize().map_err(|e| e.to_string())?;
                validate_path(&candidate)?;
                if manifest(&candidate)? == incoming {
                    path = candidate;
                    break 'roots;
                }
            }
        }
    }
    let missing = missing_aliases(&path, name)?;
    for alias in &missing {
        require_untracked(alias)?;
    }
    let exists = path.try_exists().map_err(|e| e.to_string())?;
    let live = if exists {
        validate_path(&path)?;
        Some(manifest(&path)?)
    } else {
        None
    };
    // A crash between the atomic rename and the binding commit must not
    // turn our own installation into a protected personal directory. Only
    // the precise staged directory can complete an interrupted creation.
    let mut installation = Installation::read(&path)?;
    let source = Installation::source(db, id)?;
    let same_package = exists
        && installation.managed
        && indexer::folder_identity_matches(&path, &installation.directory)?
        && live.as_ref() == Some(&installation.hash);
    let recovering = same_package && installation.sources.contains(&source);
    let write = live.as_ref() != Some(&incoming);
    if write {
        if used_elsewhere(db, id, &path)? {
            return Err(
                "Another shared skill uses this global folder. Existing files were preserved."
                    .into(),
            );
        }
        if let Some(hash) = live {
            if !recovering
                && (selected.is_none()
                    || binding["globalSkillReadOnly"] == true
                    || (binding["guards"][0] != hash
                        && indexer::local_manifest_hash("skill", &binding["base"]["files"])
                            != hash))
            {
                return Err("A different global skill already uses this name. Existing files were preserved.".into());
            }
        }
        require_untracked(&path)?;
    }
    if selected.is_none() {
        let legacy = project_paths(root, resource)?;
        crate::private_cloud::delivery::yield_to_team(db, &legacy)?;
        crate::sync::guard_unbound_destinations(binding, resource, root, &legacy)?;
    }
    installation.sources.insert(source);
    installation.hash = incoming;
    installation.managed = if selected.is_some() {
        binding["globalSkillOwned"] == true
    } else {
        !exists || same_package
    };
    if write {
        let base = if path.starts_with(shared_root()?) {
            home()?
        } else {
            path.parent().ok_or("Missing skills folder")?.to_owned()
        };
        packages::install_staged(&base, &path, files, |stage| {
            installation.directory = indexer::folder_identity(stage)?;
            installation.save(&path)
        })?;
    } else {
        installation.directory = indexer::folder_identity(&path)?;
        installation.save(&path)?;
    }
    for alias in missing {
        #[cfg(unix)]
        std::os::unix::fs::symlink(&path, &alias).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(&path, &alias).map_err(|e| e.to_string())?;
    }
    if selected.is_none() {
        let promoted =
            !path.starts_with(root) && retire_mirrors(db, root, resource, previous, reviewed)?;
        if promoted && (!exists || recovering) {
            installation.managed = false;
            installation.save(&path)?;
        }
        binding["globalSkillOwned"] = json!(installation.managed);
        // A content match does not grant permission to edit or upload an
        // unrelated personal installation, even when retiring a local copy.
        binding["globalSkillReadOnly"] = json!(exists && !same_package);
    }
    binding["globalSkillName"] = json!(name);
    binding["globalSkillPath"] = json!(path);
    binding["globalSkillSourceId"] = resource["sourceId"].clone();
    binding["globalSkillInstalled"] = json!(true);
    db::set(db, &format!("global-skill-origin:{id}"), &json!(true))?;
    Ok(vec![path])
}

/// Permanent project/source removal leaves user files alone. A temporary
/// disconnect keeps its reference so reconnect can resume clean updates.
pub(crate) fn release(db: &Connection, project: &str, source: Option<&str>) -> Result<()> {
    let entries = db::rows(
        db,
        "SELECT json_object('id',id,'path',json_extract(value,'$.globalSkillPath'))
         FROM bindings WHERE project=?1 AND json_type(value,'$.globalSkillPath')='text'
         AND (?2 IS NULL OR json_extract(value,'$.globalSkillSourceId')=?2)",
        &[&project, &source],
    )?;
    if entries.is_empty() {
        return Ok(());
    }
    let _lock = lock()?;
    for entry in entries {
        let path = Path::new(entry["path"].as_str().ok_or("Missing global path")?);
        let id = entry["id"].as_str().ok_or("Missing skill")?;
        let mut installation = Installation::read(path)?;
        if installation.sources.remove(&Installation::source(db, id)?) {
            installation.save(path)?;
        }
    }
    Ok(())
}

pub(crate) fn remove(db: &Connection, resource: &Value, binding: &mut Value) -> Result<()> {
    // Revocation can detach a personal selection even after its owner
    // moved the folder. No filesystem operation targets a personal path.
    let path = if binding["globalSkillOwned"] == true {
        selected(binding, resource)?.ok_or("Missing global skill")?
    } else {
        PathBuf::from(
            binding["globalSkillPath"]
                .as_str()
                .ok_or("Missing global skill")?,
        )
    };
    let mut installation = Installation::read(&path)?;
    let id = resource["resourceId"].as_str().ok_or("Missing skill")?;
    installation.sources.remove(&Installation::source(db, id)?);
    if binding["globalSkillOwned"] == true
        && installation.managed
        && !used_elsewhere(
            db,
            resource["resourceId"].as_str().ok_or("Missing skill")?,
            &path,
        )?
    {
        if path != shared_root()?.join(name(resource)?) {
            return Err("Unexpected global skill location".into());
        }
        if path.exists() {
            validate_path(&path)?;
            if manifest(&path)? != binding["guards"][0] {
                return Err("Global skill changed during sync".into());
            }
            require_untracked(&path)?;
            fs::remove_dir_all(&path).map_err(|e| e.to_string())?;
        }
        for alias in aliases(&path, name(resource)?)? {
            if fs::read_link(&alias).is_ok_and(|p| p == path) {
                packages::check_existing_directory(
                    &native::claude_home()?
                        .canonicalize()
                        .map_err(|e| e.to_string())?,
                    alias.parent().ok_or("Missing skills folder")?,
                )?;
                require_untracked(&alias)?;
                #[cfg(unix)]
                fs::remove_file(alias).map_err(|e| e.to_string())?;
                #[cfg(windows)]
                fs::remove_dir(alias).map_err(|e| e.to_string())?;
            }
        }
    }
    installation.save(&path)?;
    for key in [
        "globalSkillName",
        "globalSkillPath",
        "globalSkillSourceId",
        "globalSkillOwned",
        "globalSkillReadOnly",
        "globalSkillInstalled",
    ] {
        binding
            .as_object_mut()
            .ok_or("Missing binding")?
            .remove(key);
    }
    binding["paths"] = json!([]);
    db::set(
        db,
        &format!(
            "global-skill-origin:{}",
            resource["resourceId"].as_str().ok_or("Missing skill")?
        ),
        &Value::Null,
    )
}
