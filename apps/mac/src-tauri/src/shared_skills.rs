//! A shared skill has one writable directory. Project bindings select which
//! global directories a scan can see. Discovery alone never selects a skill.
use crate::{
    db::{self, Result},
    global_skills, indexer, native, packages,
};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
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
    } else if path != shared_root()?.join(name(resource)?) || binding["globalSkillOwned"] != true {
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
    fs2::FileExt::try_lock_exclusive(&file)
        .map_err(|e| format!("Global skills are busy. Retry sync. {e}"))?;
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

fn manifest(path: &Path) -> Result<String> {
    Ok(indexer::manifest_hash(&json!(packages::directory(path)?)))
}

pub(crate) fn used_elsewhere(db: &Connection, id: &str, path: &Path) -> Result<bool> {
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
        if indexer::has_git_repository(root)
            && crate::git_artifacts::untracked(
                root,
                path.strip_prefix(root).map_err(|e| e.to_string())?,
            )
            .is_err()
        {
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
        for (_, folder) in global_skills::roots()? {
            let candidate = folder.join(name);
            if !fs::symlink_metadata(&candidate).is_ok_and(|m| m.is_dir()) {
                continue;
            }
            packages::check_existing_directory(folder.parent().ok_or("Missing home")?, &candidate)?;
            let candidate = candidate.canonicalize().map_err(|e| e.to_string())?;
            validate_path(&candidate)?;
            if manifest(&candidate)? == incoming {
                path = candidate;
                break;
            }
        }
    }
    let missing = missing_aliases(&path, name)?;
    let exists = path.try_exists().map_err(|e| e.to_string())?;
    let live = if exists {
        validate_path(&path)?;
        Some(manifest(&path)?)
    } else {
        None
    };
    if live.as_ref() != Some(&incoming) {
        if used_elsewhere(db, id, &path)? {
            return Err(
                "Another shared skill uses this global folder. Existing files were preserved."
                    .into(),
            );
        }
        if let Some(hash) = live {
            if selected.is_none()
                || binding["globalSkillReadOnly"] == true
                || (binding["guards"][0] != hash
                    && indexer::local_manifest_hash("skill", &binding["base"]["files"]) != hash)
            {
                return Err("A different global skill already uses this name. Existing files were preserved.".into());
            }
        }
        let base = if path.starts_with(shared_root()?) {
            home()?
        } else {
            path.parent().ok_or("Missing skills folder")?.to_owned()
        };
        require_untracked(&path)?;
        packages::install(&base, &path, files)?;
    }
    for alias in missing {
        require_untracked(&alias)?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(&path, &alias).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        std::os::windows::fs::symlink_dir(&path, &alias).map_err(|e| e.to_string())?;
    }
    if selected.is_none() {
        let promoted =
            !path.starts_with(root) && retire_mirrors(db, root, resource, previous, reviewed)?;
        let managed: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM bindings WHERE json_extract(value,'$.globalSkillPath')=? AND json_extract(value,'$.globalSkillOwned')=1)",
            [path.to_str()], |row| row.get(0)
        ).map_err(|e|e.to_string())?;
        binding["globalSkillOwned"] = json!(managed || (!exists && !promoted));
        // A content match (including a cached global-origin badge) does not
        // grant permission to edit or upload a personal installation.
        binding["globalSkillReadOnly"] = json!(exists && !managed && !promoted);
    }
    binding["globalSkillName"] = json!(name);
    binding["globalSkillPath"] = json!(path);
    binding["globalSkillSourceId"] = resource["sourceId"].clone();
    binding["globalSkillInstalled"] = json!(true);
    db::set(db, &format!("global-skill-origin:{id}"), &json!(true))?;
    Ok(vec![path])
}

pub(crate) fn remove(db: &Connection, resource: &Value, binding: &mut Value) -> Result<()> {
    let path = selected(binding, resource)?.ok_or("Missing global skill")?;
    if binding["globalSkillOwned"] == true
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
