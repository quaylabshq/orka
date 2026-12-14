//! Delivers the signed-in account's Only me memories and skills to each
//! machine it signs in on, so an item saved on one machine reaches the
//! assistants on the others.
//!
//! A complete listing of the account's items drives delivery, and each write
//! checks the account first. A memory joins its project's prompt context with
//! the Only me label, and stays out of the checkout. A skill installs into
//! the project's checkout as a Team skill does, under the script rule: a
//! version whose scripts this machine hasn't approved waits, and the previous
//! one stays. Delivery stops while the account keeps assistants and thencee
//! from reading its Only me items, and what the listing no longer holds leaves
//! again. It removes only the copies it installed that nobody changed since.
//!
//! The team wins a collision. An item the team holds under the same ID, a
//! skill whose folder a Team skill uses, and a folder delivery didn't install,
//! such as the skill on the machine that saved it, stay as they are.

use super::{check_account, ACCOUNT_CHANGED, ITEMS, SETTINGS};
use crate::{
    db::{self, Result},
    git_artifacts::{self, Excludes, ProtectionError},
    indexer, memory_context,
    onboarding::discovery,
    packages, projects, sources, sync,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::Connection;
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

/// A project's delivered memories, under `{MEMORIES}:{project}`.
const MEMORIES: &str = "only-me-memories";
/// The most memories, newest first, and the largest one a project receives.
const MEMORY_ITEMS: usize = 128;
const MEMORY_BYTES: usize = 64 * 1024;
/// The skill copies delivery installed on this machine, for every account of
/// the profile, so a sync of another account removes them too.
const SKILLS: &str = "only-me-skills.json";
const SKILL_FOLDERS: [&str; 2] = [".agents/skills", ".claude/skills"];
/// A skill that failed to arrive, or whose scripts wait for approval, as
/// `{project}:{FAILED}:{item}:{title}` in errors. The Sync panel heads the
/// row with the title.
const FAILED: &str = "only-me-skill";
/// Why a version of an Only me skill doesn't install on this machine yet.
const HELD: &str =
    "Scripts in this Only me skill wait for approval on this Mac. Orka can’t approve them yet.";
/// How Hosted MCP labels an Only me block in project context.
pub(crate) const LABEL: &str = "Only me: visible only to you. Don't quote it into Team items.";

fn scope(owner: &str, origin: &str) -> Value {
    json!([owner, origin.trim_end_matches('/')])
}

/// The account and service `db` belongs to, as delivery records them.
fn signed_in(db: &Connection) -> Result<Value> {
    let (user, config) = (db::get(db, "user")?, db::get(db, "config")?);
    Ok(match (user.as_str(), config["apiUrl"].as_str()) {
        (Some(owner), Some(origin)) => scope(owner, origin),
        _ => Value::Null,
    })
}

/// Whether the service refused this sign-in its Only me items, as it does for
/// thencee while the account pauses their use.
pub(crate) fn refused(error: &str) -> bool {
    sync::SyncError(error).status() == Some(403)
}

/// The account's Only me memories delivered to a project, for its prompt
/// context. Each is labelled `onlyMe`.
pub(crate) fn memories(db: &Connection, project: &Value) -> Result<Vec<memory_context::Entry>> {
    let id = project["id"].as_str().ok_or("Missing project")?;
    let delivered = db::get(db, &format!("{MEMORIES}:{id}"))?;
    if delivered.is_null() || delivered["scope"] != signed_in(db)? {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for item in delivered["items"].as_array().into_iter().flatten() {
        let (Some(item_id), Some(text)) = (item["id"].as_str(), item["text"].as_str()) else {
            continue;
        };
        if team_holds(db, id, item_id)? {
            continue;
        }
        entries.push(memory_context::Entry {
            resource: json!({
                "resourceId":item_id,"kind":"memory","title":item["title"],
                "revision":item["revision"],"onlyMe":true,
                "files":[{"hash":db::digest(text.as_bytes())}],
            }),
            text: text.to_owned(),
            fingerprint: String::new(),
        });
    }
    Ok(entries)
}

fn team_holds(db: &Connection, project: &str, id: &str) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM resources WHERE project=?1 AND id=?2
            AND coalesce(json_extract(value,'$.deleted'),0)=0)",
        rusqlite::params![project, id],
        |row| row.get(0),
    )
    .map_err(|error| error.to_string())
}

/// Brings this machine in line with a complete listing of the account's Only
/// me items. A sign-in the service refuses them gets none.
pub(crate) async fn deliver(owner: &str, origin: &str, items: &[Value]) -> Result<()> {
    match deliver_listed(owner, origin, items).await {
        Err(error) if refused(&error) => withdraw(owner, origin),
        result => result,
    }
}

async fn deliver_listed(owner: &str, origin: &str, items: &[Value]) -> Result<()> {
    let projects = projects_here(&check_account(owner, origin)?)?;
    let listed: Vec<&Value> = items
        .iter()
        .filter(|item| {
            matches!(item["kind"].as_str(), Some("memory" | "skill"))
                && item["projectId"]
                    .as_str()
                    .is_some_and(|id| projects.contains_key(id))
        })
        .collect();
    if listed.is_empty() {
        return withdraw(owner, origin);
    }
    // Assistants and thencee use Only me items only while the account allows it.
    let asked = db::now();
    let settings = sync::api_at(owner, origin, "GET", SETTINGS, None).await?;
    if settings["allowMcpRead"] != true {
        return withdraw(owner, origin);
    }
    let db = check_account(owner, origin)?;
    if !paused_since(&db, &asked)? {
        // Reads were allowed again since this Mac paused them.
        db::set(&db, PAUSED, &Value::Null)?;
    }
    let memories = deliver_memories(owner, origin, &projects, &listed, &asked).await;
    if paused_since(&check_account(owner, origin)?, &asked)? {
        return memories;
    }
    // A memory that fails to arrive holds back no skill.
    let original = read_ledger()?;
    let mut ledger = original.clone();
    let delivered = deliver_skills(owner, origin, &projects, &listed, &mut ledger).await;
    if ledger != original {
        write_ledger(&ledger)?;
    }
    delivered.and(memories)
}

/// The active projects delivery reaches. A thencee engine reaches its own.
fn projects_here(db: &Connection) -> Result<BTreeMap<String, Value>> {
    let own = crate::host::get().standalone_project();
    Ok(db::rows(
        db,
        &format!("SELECT value FROM projects WHERE {}", projects::ACTIVE),
        &[],
    )?
    .into_iter()
    .filter_map(|project| Some((project["id"].as_str()?.to_owned(), project)))
    .filter(|(id, _)| own.is_none_or(|own| own == id))
    .collect())
}

/// The connected folders of the projects delivery reaches. A change to them
/// has the account's items listed again, so a folder connected since the last
/// listing gets its skills at the next sync.
pub(crate) fn folders(db: &Connection) -> Result<Value> {
    let mut folders: Vec<Value> = projects_here(db)?
        .values()
        .flat_map(sources::views)
        .filter(|view| view["path"].is_string())
        .map(|view| json!([view["id"], view["sourceId"], view["path"]]))
        .collect();
    folders.sort_by_key(Value::to_string);
    Ok(json!(folders))
}

async fn deliver_memories(
    owner: &str,
    origin: &str,
    projects: &BTreeMap<String, Value>,
    listed: &[&Value],
    asked: &str,
) -> Result<()> {
    let scope = scope(owner, origin);
    let mut delivered = BTreeMap::new();
    for project in projects.keys() {
        let previous = db::get(
            &check_account(owner, origin)?,
            &format!("{MEMORIES}:{project}"),
        )?;
        let known: BTreeMap<&str, &Value> = if previous["scope"] == scope {
            previous["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|item| Some((item["id"].as_str()?, item)))
                .collect()
        } else {
            BTreeMap::new()
        };
        let mut items = Vec::new();
        // The listing is newest first.
        for item in listed
            .iter()
            .filter(|item| item["kind"] == "memory" && item["projectId"] == project.as_str())
            .take(MEMORY_ITEMS)
        {
            let Some(id) = item["id"].as_str() else {
                continue;
            };
            match known.get(id) {
                Some(known) if known["revision"] == item["revision"] => {
                    items.push((*known).clone());
                }
                _ => items.extend(read_memory(owner, origin, project, id).await?),
            }
        }
        if !items.is_empty() {
            delivered.insert(project.clone(), items);
        }
    }
    let db = check_account(owner, origin)?;
    let tx = db
        .unchecked_transaction()
        .map_err(|error| error.to_string())?;
    clear_memories(&tx)?;
    if paused_since(&tx, asked)? {
        return tx.commit().map_err(|error| error.to_string());
    }
    for (project, items) in delivered {
        db::set(
            &tx,
            &format!("{MEMORIES}:{project}"),
            &json!({"scope":scope,"items":items}),
        )?;
    }
    tx.commit().map_err(|error| error.to_string())
}

/// A listed item in full, or `None` when the service no longer has it.
async fn read(owner: &str, origin: &str, id: &str) -> Result<Option<Value>> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Ok(None);
    }
    match sync::api_at(owner, origin, "GET", &format!("{ITEMS}/{id}"), None).await {
        Ok(item) => Ok(Some(item)),
        Err(error) if sync::SyncError(&error).status() == Some(404) => Ok(None),
        Err(error) => Err(error),
    }
}

/// A listed memory in full, or `None` when the service no longer has it or
/// it is too large to deliver.
async fn read_memory(owner: &str, origin: &str, project: &str, id: &str) -> Result<Option<Value>> {
    let Some(item) = read(owner, origin, id).await? else {
        return Ok(None);
    };
    Ok(item["content"]["text"]
        .as_str()
        .filter(|text| {
            item["id"] == id
                && item["kind"] == "memory"
                && item["projectId"] == project
                && text.len() <= MEMORY_BYTES
        })
        .map(|text| json!({"id":id,"title":item["title"],"revision":item["revision"],"text":text})))
}

/// When this Mac last paused the account's Only me reads.
const PAUSED: &str = "only-me-paused";

/// Records this Mac pausing or resuming the account's Only me reads. A pause
/// takes delivered memories out of prompts at once, and a sync that asked for
/// the setting before it delivers nothing more.
pub(crate) fn set_paused(db: &Connection, paused: bool) -> Result<()> {
    if !paused {
        return db::set(db, PAUSED, &Value::Null);
    }
    let tx = db
        .unchecked_transaction()
        .map_err(|error| error.to_string())?;
    db::set(&tx, PAUSED, &json!(db::now()))?;
    clear_memories(&tx)?;
    tx.commit().map_err(|error| error.to_string())
}

/// Whether this Mac paused the account's reads since a sync `asked` for the
/// setting.
fn paused_since(db: &Connection, asked: &str) -> Result<bool> {
    Ok(db::get(db, PAUSED)?
        .as_str()
        .is_some_and(|paused| paused >= asked))
}

fn clear_memories(db: &Connection) -> Result<()> {
    db.execute(
        "DELETE FROM meta WHERE key LIKE ?1",
        [format!("{MEMORIES}:%")],
    )
    .map(drop)
    .map_err(|error| error.to_string())
}

fn clear_failures(db: &Connection) -> Result<()> {
    db.execute(
        "DELETE FROM errors WHERE source LIKE ?1",
        [format!("%:{FAILED}:%")],
    )
    .map(drop)
    .map_err(|error| error.to_string())
}

/// Installs the listed skills, and removes the copies delivery installed that
/// the account no longer keeps here. A skill that fails to arrive, or whose
/// scripts wait for approval, keeps what it had and says so until a later
/// listing delivers it.
async fn deliver_skills(
    owner: &str,
    origin: &str,
    projects: &BTreeMap<String, Value>,
    listed: &[&Value],
    ledger: &mut Map<String, Value>,
) -> Result<()> {
    let scope = scope(owner, origin);
    let mut kept = BTreeSet::new();
    let mut failures = Vec::new();
    for item in listed.iter().filter(|item| item["kind"] == "skill") {
        let (Some(id), Some(project)) = (
            item["id"].as_str(),
            item["projectId"].as_str().and_then(|id| projects.get(id)),
        ) else {
            continue;
        };
        let source = format!(
            "{}:{FAILED}:{id}:{}",
            project["id"].as_str().unwrap_or_default(),
            item["title"].as_str().unwrap_or_default()
        );
        match deliver_skill(owner, origin, &scope, project, item, ledger).await {
            Ok(true) => {
                kept.insert(id.to_owned());
                if ledger
                    .get(id)
                    .is_some_and(|entry| entry["held"].is_object())
                {
                    failures.push((source, HELD.to_owned()));
                }
            }
            Ok(false) => {}
            Err(error)
                if sync::temporary_service_failure(&error)
                    || sync::signed_out(&error)
                    || refused(&error)
                    || error == ACCOUNT_CHANGED
                    || error == crate::host::CHECKOUT_CHANGED =>
            {
                return Err(error);
            }
            Err(error) => {
                if ledger.contains_key(id) {
                    kept.insert(id.to_owned());
                }
                failures.push((source, format!("This Only me skill didn’t arrive: {error}")));
            }
        }
    }
    crate::host::get().check_checkout()?;
    let db = check_account(owner, origin)?;
    sweep(&db, &scope, &kept, ledger)?;
    clear_failures(&db)?;
    for (source, error) in failures {
        sync::record_result(&db, &source, Err(error))?;
    }
    Ok(())
}

/// Delivers one listed skill, and returns whether this machine keeps the copy
/// delivery has for it.
async fn deliver_skill(
    owner: &str,
    origin: &str,
    scope: &Value,
    project: &Value,
    item: &Value,
    ledger: &mut Map<String, Value>,
) -> Result<bool> {
    let id = item["id"].as_str().ok_or("Missing Only me item")?;
    let (Some(listed), Some((view, name))) = (item["revision"].as_u64(), placement(project, item))
    else {
        return Ok(false);
    };
    let project_id = view["id"].as_str().ok_or("Missing project")?;
    let root = PathBuf::from(view["path"].as_str().ok_or("Connect a folder")?);
    let paths: Vec<PathBuf> = SKILL_FOLDERS
        .iter()
        .map(|folder| root.join(folder).join(&name))
        .collect();
    let entry = match ledger.get(id) {
        // Another account's copy stays until that copy is removed.
        Some(entry) if entry["scope"] != *scope => return Ok(false),
        Some(entry) => entry.clone(),
        None => json!({}),
    };
    let db = check_account(owner, origin)?;
    if team_claims(&db, &view, id, &name, &paths)? {
        return Ok(false);
    }
    let ours = |path: &PathBuf| {
        entry["paths"]
            .as_array()
            .is_some_and(|known| known.contains(&json!(path)))
    };
    if paths
        .iter()
        .any(|path| !ours(path) && fs::symlink_metadata(path).is_ok())
    {
        return Ok(ledger.contains_key(id));
    }
    if entry["revision"] == listed {
        return Ok(true);
    }
    // A held version stays held until this machine approves its scripts.
    if let Some(fingerprint) = entry["held"]["fingerprint"].as_str() {
        if entry["held"]["revision"] == listed
            && !sync::shared_script_approval(&db, project_id, id, fingerprint)?
        {
            return Ok(true);
        }
    }
    let Some(full) = read(owner, origin, id).await? else {
        return Ok(false);
    };
    if full["id"] != id
        || full["kind"] != "skill"
        || full["projectId"] != project_id
        || full["title"] != name.as_str()
    {
        return Ok(false);
    }
    let revision = full["revision"].as_u64().ok_or("Missing skill revision")?;
    let files = skill_files(&full)?;
    let package = json!({ "files": files });
    let scripts = orka_sync::skill_scripts::resource_manifest(&package);
    let fingerprint =
        (!scripts.is_empty()).then(|| orka_sync::skill_scripts::fingerprint(&scripts));
    let mut record = entry.clone();
    record["scope"] = scope.clone();
    record["project"] = json!(project_id);
    record["root"] = json!(root);
    if record["paths"].is_null() {
        record["paths"] = json!([]);
    }
    if let Some(fingerprint) = &fingerprint {
        // The script rule: scripts this machine hasn't run before wait for its
        // approval, and the version installed before stays.
        if entry["scripts"] != *fingerprint
            && !sync::shared_script_approval(&db, project_id, id, fingerprint)?
        {
            record["held"] = json!({
                "revision":revision,"fingerprint":fingerprint,
                "scripts":scripts.keys().collect::<Vec<_>>(),
            });
            ledger.insert(id.to_owned(), record);
            return Ok(true);
        }
    }
    let known: Vec<&str> = [entry["hash"].as_str(), entry["pending"].as_str()]
        .into_iter()
        .flatten()
        .collect();
    // A copy changed on this machine since delivery installed it stays as it is.
    if paths
        .iter()
        .any(|path| fs::symlink_metadata(path).is_ok() && !unchanged(path, &root, &known))
    {
        return Ok(true);
    }
    crate::host::get().check_checkout()?;
    sources::validate(&view)?;
    if let Some((checkout, mut excludes)) = excludes(&root)? {
        let mut added = Vec::new();
        for path in &paths {
            let relative = path
                .strip_prefix(&checkout)
                .map_err(|error| error.to_string())?;
            let protected = excludes.protect(&checkout, relative, false);
            if protected.is_ok() {
                if !ours(path) {
                    added.push(relative);
                }
                continue;
            }
            // Git would offer the copy for a commit, so it isn't delivered, and
            // the rules added for it go again.
            for relative in added {
                excludes.release(relative)?;
            }
            return match protected {
                Err(ProtectionError::Failed(error)) => Err(error),
                _ => Ok(ledger.contains_key(id)),
            };
        }
    } else if indexer::has_git_repository(&root) {
        // A repository Orka keeps no exclude rules for, such as a home folder
        // kept in Git, gets a copy only where Git already ignores it.
        for path in &paths {
            if !git_artifacts::ignored(&root, path)? {
                return Ok(ledger.contains_key(id));
            }
        }
    }
    // Recorded before the files change, so an interrupted install still
    // counts as delivery's own.
    let hash = indexer::manifest_hash(&package["files"]);
    record["paths"] = json!(paths);
    record["pending"] = json!(hash);
    record["held"] = Value::Null;
    ledger.insert(id.to_owned(), record.clone());
    write_ledger(ledger)?;
    check_account(owner, origin)?;
    for path in &paths {
        packages::install(&root, path, &files)?;
    }
    record["revision"] = json!(revision);
    record["hash"] = json!(hash);
    record["pending"] = Value::Null;
    record["scripts"] = json!(fingerprint);
    ledger.insert(id.to_owned(), record);
    crate::codex_skills::queue(&db, &view, true)?;
    Ok(true)
}

/// The connected repository of the project where an Only me skill belongs,
/// and its folder name: the repository whose skill of that name has the
/// item's ID, as on the machine that saved it.
fn placement(project: &Value, item: &Value) -> Option<(Value, String)> {
    let id = item["id"].as_str()?;
    let name = item["title"].as_str()?;
    if name.starts_with('.') || name.contains(['/', '\\']) || packages::safe_relative(name).is_err()
    {
        return None;
    }
    sources::views(project)
        .into_iter()
        .find(|view| {
            view["path"].is_string()
                && sources::resource_id(view, "skill", name).is_ok_and(|candidate| candidate == id)
        })
        .map(|view| (view, name.to_owned()))
}

/// Whether the team holds an item under this ID or a skill in this folder, or
/// a Team skill installed here uses one of the folders.
fn team_claims(
    db: &Connection,
    view: &Value,
    id: &str,
    name: &str,
    paths: &[PathBuf],
) -> Result<bool> {
    let claimed: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM resources WHERE project=?1
                AND coalesce(json_extract(value,'$.deleted'),0)=0
                AND (id=?2 OR (json_extract(value,'$.kind')='skill'
                  AND json_extract(value,'$.logicalPath')=?3
                  AND coalesce(json_extract(value,'$.sourceId'),'')=?4)))",
            rusqlite::params![
                view["id"].as_str().ok_or("Missing project")?,
                id,
                name,
                view["sourceId"].as_str().unwrap_or_default(),
            ],
            |row| row.get(0),
        )
        .map_err(|error| error.to_string())?;
    if claimed {
        return Ok(true);
    }
    for path in paths {
        if team_bound(db, path)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn team_bound(db: &Connection, path: &Path) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM bindings b, json_each(b.value,'$.paths') p
            WHERE p.value=?1 AND coalesce(json_extract(b.value,'$.base.revision'),0)>0)",
        [path.to_str().ok_or("Invalid skill folder")?],
        |row| row.get(0),
    )
    .map_err(|error| error.to_string())
}

/// An Only me skill's files, saved for an install to read, under the limits
/// of a shared skill.
fn skill_files(item: &Value) -> Result<Vec<Value>> {
    const LIMITS: &str = "Skill exceeds size limits";
    let listed = item["content"]["files"]
        .as_array()
        .ok_or("Missing skill files")?;
    if listed.len() > 200 {
        return Err(LIMITS.into());
    }
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    let mut total = 0;
    for file in listed {
        let path = packages::portable_relative(&packages::safe_relative(
            file["path"].as_str().ok_or("Missing skill file path")?,
        )?)?;
        if !seen.insert(path.clone()) {
            return Err("Skill lists a file twice".into());
        }
        let content = file["content"]
            .as_str()
            .ok_or("Missing skill file content")?;
        let bytes = if file["encoding"] == "base64" {
            STANDARD
                .decode(content)
                .map_err(|_| "Unreadable skill file")?
        } else {
            content.as_bytes().to_vec()
        };
        total += bytes.len();
        if bytes.len() > 1_000_000 || total > 4_000_000 {
            return Err(LIMITS.into());
        }
        files.push(json!({
            "path":path,"hash":db::blob(&bytes)?,"size":bytes.len(),
            "executable":file["executable"] == true,
        }));
    }
    files.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    if !files.iter().any(|file| file["path"] == "SKILL.md") {
        return Err("Skill is missing SKILL.md".into());
    }
    packages::reject_env_files(&files)?;
    Ok(files)
}

/// Whether a skill folder still holds a version delivery installed there.
fn unchanged(path: &Path, root: &Path, known: &[&str]) -> bool {
    sync::live_hash(&json!({ "paths": [path] }), "skill", root)
        .is_ok_and(|hashes| hashes.iter().all(|hash| known.contains(&hash.as_str())))
}

/// The Git excludes of the checkout holding `root`. They keep a delivered
/// skill out of Git status, so it isn't committed by accident.
fn excludes(root: &Path) -> Result<Option<(PathBuf, Excludes)>> {
    let home = crate::worktrees::home()?;
    discovery::enclosing_checkout(root, &home)
        .map(|checkout| {
            let common = discovery::registered_worktree(&checkout)
                .map(|(_, common)| common)
                .or_else(|| discovery::primary_common_dir(&checkout))
                .ok_or("Cannot validate the skill folder's Git checkout")?;
            let excludes = Excludes::open(&common)?;
            Ok((checkout, excludes))
        })
        .transpose()
}

fn ledger_path() -> Result<PathBuf> {
    Ok(db::root()?.join(SKILLS))
}

fn read_ledger() -> Result<Map<String, Value>> {
    match fs::read(ledger_path()?) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(Value::Object(ledger)) => Ok(ledger),
            _ => Err("Unreadable record of delivered Only me skills".into()),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Map::new()),
        Err(error) => Err(error.to_string()),
    }
}

/// The ledger as passes that check many items read it: a scan asks about each
/// item it finds, so the file is parsed again only once it changes. A ledger
/// that can't be read counts as delivering nothing there, and says so once,
/// so a damaged file never stops indexing.
fn known_copies() -> std::sync::Arc<Map<String, Value>> {
    type Stamp = (PathBuf, u64, std::time::SystemTime);
    type Read = (Option<Stamp>, std::sync::Arc<Map<String, Value>>);
    static LAST: std::sync::Mutex<Option<Read>> = std::sync::Mutex::new(None);
    let stamp = ledger_path().ok().and_then(|path| {
        let info = fs::metadata(&path).ok()?;
        Some((path, info.len(), info.modified().ok()?))
    });
    let mut last = LAST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((read, ledger)) = last.as_ref() {
        if *read == stamp && stamp.is_some() {
            return ledger.clone();
        }
    }
    let ledger = std::sync::Arc::new(read_ledger().unwrap_or_else(|error| {
        eprintln!("Orka Only me delivery: {error}; treating it as empty");
        Map::new()
    }));
    *last = Some((stamp, ledger.clone()));
    ledger
}

/// The skill folders delivery placed on this machine, for any account, as
/// passes that leave them alone read them.
pub(crate) fn delivered_folders() -> BTreeSet<PathBuf> {
    known_copies()
        .values()
        .flat_map(|entry| entry["paths"].as_array().cloned().unwrap_or_default())
        .filter_map(|path| path.as_str().map(PathBuf::from))
        .collect()
}

fn write_ledger(ledger: &Map<String, Value>) -> Result<()> {
    let path = ledger_path()?;
    if !ledger.is_empty() {
        return db::atomic(&path, Value::Object(ledger.clone()).to_string().as_bytes());
    }
    match fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.to_string()),
        _ => Ok(()),
    }
}

/// Whether delivery placed a copy of an item on this machine, for any account.
/// Such a copy reaches the team only when someone shares it.
pub(crate) fn delivered(id: &str) -> bool {
    known_copies().get(id).is_some_and(|entry| {
        entry["paths"]
            .as_array()
            .is_some_and(|paths| !paths.is_empty())
    })
}

/// Whether the item `id`, or a folder in `paths`, is a copy delivery placed on
/// this machine, for any account. Another account's project can give the same
/// folder another item ID, so the folders count too.
pub(crate) fn delivered_copy(id: &str, paths: &Value) -> Result<bool> {
    let paths = paths.as_array().map(Vec::as_slice).unwrap_or_default();
    Ok(read_ledger()?.iter().any(|(item, entry)| {
        let copies = entry["paths"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        (item == id && !copies.is_empty()) || copies.iter().any(|copy| paths.contains(copy))
    }))
}

/// Removes the copies the account no longer keeps here: every copy of another
/// account or service, and this account's copies of items not in `kept`.
fn sweep(
    db: &Connection,
    scope: &Value,
    kept: &BTreeSet<String>,
    ledger: &mut Map<String, Value>,
) -> Result<()> {
    let ids: Vec<String> = ledger.keys().cloned().collect();
    for id in ids {
        let Some(entry) = ledger.get_mut(&id) else {
            continue;
        };
        if entry["scope"] == *scope && kept.contains(&id) {
            continue;
        }
        let remaining = remove_copies(db, entry)?;
        if remaining.is_empty() {
            ledger.remove(&id);
        } else {
            entry["paths"] = json!(remaining);
            entry["held"] = Value::Null;
        }
    }
    Ok(())
}

/// Removes an item's delivered copies that still hold what delivery installed,
/// and returns the folders that stay: copies changed on this machine. A folder
/// a Team skill now uses is the team's.
fn remove_copies(db: &Connection, entry: &Value) -> Result<Vec<Value>> {
    let root = PathBuf::from(entry["root"].as_str().ok_or("Missing skill folder")?);
    let known: Vec<&str> = [entry["hash"].as_str(), entry["pending"].as_str()]
        .into_iter()
        .flatten()
        .collect();
    let mut git = None;
    let mut remaining = Vec::new();
    let mut removed = false;
    for path in entry["paths"].as_array().into_iter().flatten() {
        let Some(path) = path.as_str().map(PathBuf::from) else {
            continue;
        };
        if !team_bound(db, &path)? && fs::symlink_metadata(&path).is_ok() {
            if !unchanged(&path, &root, &known) {
                remaining.push(json!(path));
                continue;
            }
            packages::check_existing_directory(&root, path.parent().ok_or("Missing parent")?)?;
            fs::remove_dir_all(&path).map_err(|error| error.to_string())?;
            removed = true;
        }
        if git.is_none() {
            git = Some(excludes(&root)?);
        }
        if let Some(Some((checkout, excludes))) = &mut git {
            if let Ok(relative) = path.strip_prefix(checkout.as_path()) {
                excludes.release(relative)?;
            }
        }
    }
    if removed {
        crate::codex_skills::queue(db, &json!({"id":entry["project"],"path":root}), true)?;
    }
    Ok(remaining)
}

/// Makes way for a Team skill in `paths`: removes the delivered copies there
/// that still hold what delivery installed, so the team's version installs. A
/// copy changed on this machine stays for review, as other local files do.
pub(crate) fn yield_to_team(db: &Connection, paths: &[PathBuf]) -> Result<()> {
    let original = read_ledger()?;
    let mut ledger = original.clone();
    let folders: Vec<Value> = paths.iter().map(|path| json!(path)).collect();
    for (id, entry) in &original {
        if !entry["paths"]
            .as_array()
            .is_some_and(|known| known.iter().any(|path| folders.contains(path)))
        {
            continue;
        }
        let remaining = remove_copies(db, entry)?;
        if remaining.is_empty() {
            ledger.remove(id);
        } else if let Some(entry) = ledger.get_mut(id) {
            entry["paths"] = json!(remaining);
        }
    }
    if ledger != original {
        write_ledger(&ledger)?;
    }
    Ok(())
}

/// Takes everything delivered to this account and service off this machine,
/// and the skill copies other accounts left behind.
pub(crate) fn withdraw(owner: &str, origin: &str) -> Result<()> {
    withdraw_from(&check_account(owner, origin)?)
}

/// Takes everything delivered off this machine as the signed-in account
/// changes or signs out, before the next one syncs: the skill copies nobody
/// changed, of every account, and the memories delivered to the one leaving.
pub(crate) fn withdraw_everything() -> Result<()> {
    withdraw_from(&db::open()?)
}

fn withdraw_from(db: &Connection) -> Result<()> {
    clear_memories(db)?;
    clear_failures(db)?;
    let mut ledger = read_ledger()?;
    if ledger.is_empty() {
        return Ok(());
    }
    crate::host::get().check_checkout()?;
    sweep(db, &Value::Null, &BTreeSet::new(), &mut ledger)?;
    write_ledger(&ledger)
}
