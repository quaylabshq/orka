use crate::{
    context_sharing,
    db::{self, Result},
    governance, history, indexer, native, projects, sources, worktrees,
};
use history::SessionReadError;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
use uuid::Uuid;

fn shared(db: &Connection, id: &str) -> Result<Option<Value>> {
    Ok(
        db::rows(db, "SELECT value FROM resources WHERE id=?", &[&id])?
            .into_iter()
            .next(),
    )
}

fn origin_key(
    project: &Value,
    kind: &str,
    provider: &str,
    logical: &str,
    native_id: Option<&str>,
) -> Result<String> {
    let project_id = project["id"].as_str().ok_or("Missing project")?;
    let identity = json!({"sourceId":project["sourceId"],"kind":kind,"provider":provider,"nativeId":native_id,"logicalPath":if native_id.is_some(){None}else{Some(logical)}});
    Ok(format!(
        "localResourceOrigin:{project_id}:{}",
        db::digest(identity.to_string().as_bytes())
    ))
}

pub fn origin(
    db: &Connection,
    project: &Value,
    kind: &str,
    provider: &str,
    logical: &str,
    native_id: Option<&str>,
) -> Result<Value> {
    db::get(
        db,
        &origin_key(project, kind, provider, logical, native_id)?,
    )
}

/// Keep identity and ownership outside the prunable reading catalog so an
/// archived native history retains its origin when it becomes available again.
pub fn remember_origin(
    db: &Connection,
    project: &Value,
    resource: &Value,
    binding: &Value,
) -> Result<()> {
    if !matches!(
        resource["kind"].as_str(),
        Some("memory" | "session" | "plan")
    ) || !resource["owner"].is_string()
    {
        return Ok(());
    }
    let id = resource["resourceId"].as_str().ok_or("Missing resource")?;
    let mut scope = project.clone();
    scope["sourceId"] = resource["sourceId"].clone();
    if let Some(source) = sources::for_resource(project, resource) {
        scope = source;
    }
    let key = origin_key(
        &scope,
        resource["kind"].as_str().ok_or("Missing category")?,
        resource["source"].as_str().ok_or("Missing provider")?,
        resource["logicalPath"]
            .as_str()
            .ok_or("Missing resource path")?,
        binding["nativeId"].as_str(),
    )?;
    db::set(
        db,
        &key,
        &json!({"resourceId":id,"owner":resource["owner"],"projectId":project["id"],"sourceId":resource["sourceId"],"nativeId":binding["nativeId"],"path":scope["path"],"folderIdentity":scope["folderIdentity"]}),
    )?;
    let Some(mut entry) = db::rows(db, "SELECT value FROM local_resources WHERE id=?", &[&id])?
        .into_iter()
        .next()
    else {
        return Ok(());
    };
    entry["owner"] = resource["owner"].clone();
    entry["nativeId"] = binding["nativeId"].clone();
    entry["paths"] = binding["paths"].clone();
    entry["path"] = project["path"].clone();
    entry["folderIdentity"] = project["folderIdentity"].clone();
    db::upsert(
        db,
        "local_resources",
        id,
        project["id"].as_str().ok_or("Missing project")?,
        &entry,
    )
}

fn normalize(db: &Connection, project: &Value, entry: &Value) -> Result<Option<Value>> {
    let input = &entry["resource"];
    let Some(source) = sources::for_resource(project, input) else {
        return Ok(None);
    };
    if entry["path"] != source["path"] || entry["folderIdentity"] != source["folderIdentity"] {
        return Ok(None);
    }
    let id = input["resourceId"].as_str().ok_or("Missing resource")?;
    let user = db::get(db, "user")?;
    if !user.is_string() {
        return Err("Sign in required".into());
    }
    let published = match shared(db, id)? {
        Some(resource) => Some(resource),
        // A teammate's promotion never owns this Mac's independently learned memory.
        None if input["kind"] == "memory" && input["source"] != "shared" => shared(
            db,
            &context_sharing::publication_id(
                db,
                project["id"].as_str().ok_or("Missing project")?,
                input,
            )?,
        )?
        .filter(|resource| resource["owner"] == user),
        None => None,
    };
    let mut resource = if let Some(resource) = published.filter(|r| r["deleted"] != true) {
        // A downloaded teammate copy remains the authorized shared version.
        if resource["owner"] != user || resource["files"] == input["files"] {
            return Ok(Some(resource));
        }
        let mut resource = resource;
        resource["localChanges"] = json!(true);
        resource["sharedRevision"] = resource["revision"].clone();
        resource
    } else {
        // Never resurrect a revoked teammate resource as a new personal item.
        if entry["owner"].is_string() && entry["owner"] != user {
            return Ok(None);
        }
        let mut resource = input.clone();
        resource["projectId"] = project["id"].clone();
        resource["revision"] = json!(0);
        resource["owner"] = user.clone();
        resource["local"] = json!(true);
        resource
    };
    resource["files"] = input["files"].clone();
    if input["nativeSession"] == true {
        resource["nativeSession"] = json!(true);
    }
    resource["hash"] = json!(indexer::manifest_hash(&input["files"]));
    resource["updatedBy"] = user;
    resource["updatedAt"] = entry["updatedAt"]
        .as_str()
        .or(entry["discoveredAt"].as_str())
        .map_or(json!(db::now()), |value| json!(value));
    resource["paths"] = entry["paths"].clone();
    resource["nativeId"] = entry["nativeId"].clone();
    Ok(Some(resource))
}

fn entries(db: &Connection, project: &Value, kind: &str) -> Result<Vec<Value>> {
    let id = project["id"].as_str().ok_or("Missing project")?;
    let mut entries = db::rows(db, "SELECT value FROM local_resources WHERE project=? AND json_extract(value,'$.resource.kind')=?", &[&id,&kind])?;
    for draft in db::rows(db,"SELECT value FROM drafts WHERE project=? AND json_extract(value,'$.resource.kind')=? AND json_extract(value,'$.status') IN ('local','proposed') ORDER BY rowid DESC",&[&id,&kind])? {
        if entries.iter().any(|entry| entry["resource"]["resourceId"] == draft["resource"]["resourceId"]) {
            continue;
        }
        let Some(source) = sources::for_resource(project, &draft["resource"]) else { continue };
        let mut entry = draft;
        entry["owner"] = entry["resource"]["owner"].clone();
        entry["path"] = source["path"].clone();
        entry["folderIdentity"] = source["folderIdentity"].clone();
        entry["updatedAt"] = entry["updatedAt"].as_str().or(entry["createdAt"].as_str()).map_or(Value::Null, |value| json!(value));
        entries.push(entry);
    }
    Ok(entries)
}

pub fn catalog(db: &Connection, project: &Value, kind: &str) -> Result<Value> {
    if !matches!(kind, "memory" | "session" | "plan") {
        return Err("Choose memories, sessions, or plans".into());
    }
    let errors = indexer::discover_library(db, project, kind)?;
    read_catalog(db, project, kind, errors, true)
}

/// A read-only view for exports, including private cached content when its
/// original files are gone. Keep the same ownership and source checks as reads.
pub(crate) fn cached_catalog(db: &Connection, project: &Value, kind: &str) -> Result<Value> {
    read_catalog(db, project, kind, Vec::new(), false)
}

fn read_catalog(
    db: &Connection,
    project: &Value,
    kind: &str,
    errors: Vec<String>,
    remember_origins: bool,
) -> Result<Value> {
    if !matches!(kind, "memory" | "session" | "plan") {
        return Err("Choose memories, sessions, or plans".into());
    }
    let mut resources = BTreeMap::new();
    let mut native_sessions = BTreeMap::new();
    let mut native_forks = Vec::new();
    for mut entry in entries(db, project, kind)? {
        if let Some(mut resource) = normalize(db, project, &entry)? {
            if remember_origins && resource["revision"].as_u64().unwrap_or(0) > 0 {
                entry["owner"] = resource["owner"].clone();
                let mut native = entry["resource"].clone();
                native["owner"] = resource["owner"].clone();
                remember_origin(db, project, &native, &entry)?;
                let local_id = entry["resource"]["resourceId"]
                    .as_str()
                    .ok_or("Missing resource")?;
                // Preserve provenance after access revocation removes shared state.
                if !db::rows(
                    db,
                    "SELECT value FROM local_resources WHERE id=?",
                    &[&local_id],
                )?
                .is_empty()
                {
                    db::upsert(
                        db,
                        "local_resources",
                        local_id,
                        project["id"].as_str().ok_or("Missing project")?,
                        &entry,
                    )?;
                }
            }
            if resource["kind"] == "session" {
                let id = resource["resourceId"].as_str().ok_or("Missing session")?;
                let mut fork = crate::session_forks::info(db, id)?;
                if fork.is_null() {
                    let parts = resource["logicalPath"]
                        .as_str()
                        .unwrap_or("")
                        .split('/')
                        .collect::<Vec<_>>();
                    if parts.len() == 5
                        && parts[1] == "forks"
                        && Uuid::parse_str(parts[2]).is_ok()
                        && Uuid::parse_str(parts[4]).is_ok()
                        && ["desktop", "terminal", "warp", "iterm2"].contains(&parts[3])
                    {
                        fork = json!({"parentId":parts[2],"nativeId":entry["nativeId"],"destination":parts[3],"createdAt":resource["updatedAt"]});
                    }
                }
                if let Some(native_id) = entry["nativeId"].as_str() {
                    let scope = (
                        resource["sourceId"].as_str().unwrap_or("").to_owned(),
                        resource["source"].as_str().unwrap_or("").to_owned(),
                        resource["owner"].as_str().unwrap_or("").to_owned(),
                    );
                    native_sessions
                        .entry((scope.clone(), native_id.to_owned()))
                        .and_modify(|known| *known = None)
                        .or_insert(Some(id.to_owned()));
                    if let Some(parent) = entry["nativeParentId"].as_str() {
                        native_forks.push((id.to_owned(), (scope, parent.to_owned())));
                    }
                }
                if !fork.is_null() {
                    resource["fork"] = fork;
                }
            }
            if let Some(object) = resource.as_object_mut() {
                object.remove("paths");
                object.remove("nativeId");
            }
            resources.insert(
                resource["resourceId"]
                    .as_str()
                    .ok_or("Missing resource")?
                    .to_owned(),
                resource,
            );
        }
    }
    for (child, parent_key) in native_forks {
        if let Some(Some(parent)) = native_sessions.get(&parent_key) {
            if child != *parent {
                if let Some(resource) = resources.get_mut(&child) {
                    resource["nativeForkParentId"] = json!(parent);
                }
            }
        }
    }
    let resources = resources.into_values().collect::<Vec<_>>();
    Ok(json!({"resources":resources,"errors":errors}))
}

#[tauri::command]
pub async fn local_resource_catalog(
    project_id: String,
    kind: String,
    account_id: String,
    service_origin: String,
    refresh: Option<bool>,
) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let refresh = refresh.unwrap_or(true);
        let lock = if refresh { projects::try_lock()? } else { None };
        let db = db::open()?;
        // A read transaction sees one committed catalog even while the daemon
        // updates projects, ownership, and discoveries on another connection.
        let tx = db
            .unchecked_transaction()
            .map_err(|error| error.to_string())?;
        if db::get(&tx, "user")? != account_id
            || db::get(&tx, "config")?["apiUrl"]
                .as_str()
                .map(|value| value.trim_end_matches('/'))
                != Some(service_origin.trim_end_matches('/'))
        {
            return Err("Account or service changed. Open the collection again.".into());
        }
        let project = governance::project(&tx, &project_id)?;
        if lock.is_some() {
            // Discovery owns per-source transactions and provenance writes.
            tx.commit().map_err(|error| error.to_string())?;
            catalog(&db, &project, &kind)
        } else {
            let mut catalog = read_catalog(&tx, &project, &kind, Vec::new(), false)?;
            catalog["refreshPending"] = json!(refresh);
            Ok(catalog)
        }
    })
    .await
    .map_err(|error| error.to_string())?
}

fn local_entry(db: &Connection, id: &str) -> Result<Option<(Value, Value)>> {
    let published = shared(db, id)?;
    let direct = db::rows(db, "SELECT value FROM local_resources WHERE id=?", &[&id])?
        .into_iter()
        .next();
    let project_id = direct
        .as_ref()
        .and_then(|entry| {
            entry["projectId"]
                .as_str()
                .or(entry["resource"]["projectId"].as_str())
        })
        .or_else(|| {
            published
                .as_ref()
                .and_then(|resource| resource["projectId"].as_str())
        });
    let project_id = match project_id {
        Some(id) => id.to_owned(),
        None => db::rows(db,"SELECT json_object('projectId',project) FROM local_resources WHERE id=? UNION ALL SELECT json_object('projectId',project) FROM drafts WHERE json_extract(value,'$.resource.resourceId')=? LIMIT 1",&[&id,&id])?.first().and_then(|entry| entry["projectId"].as_str()).ok_or("Resource unavailable")?.to_owned(),
    };
    let project = governance::project(db, &project_id)?;
    if let Some(entry) = direct.filter(|entry| {
        matches!(
            entry["resource"]["kind"].as_str(),
            Some("memory" | "session" | "plan")
        )
    }) {
        return Ok(Some((project, entry)));
    }
    let user = db::get(db, "user")?;
    let owns_publication = published
        .as_ref()
        .is_some_and(|resource| resource["owner"] == user);
    for kind in ["memory", "session", "plan"] {
        for entry in entries(db, &project, kind)? {
            if entry["resource"]["resourceId"] == id
                || (entry["resource"]["kind"] == "memory"
                    && entry["resource"]["source"] != "shared"
                    && owns_publication
                    && context_sharing::publication_id(db, &project_id, &entry["resource"])? == id)
            {
                return Ok(Some((project, entry)));
            }
        }
    }
    Ok(None)
}

/// Local reading content is deliberately separate from governance::resource,
/// which remains the source for every operation that mutates shared resources.
pub fn resource(db: &Connection, id: &str) -> Result<Value> {
    if let Some((project, entry)) = local_entry(db, id)? {
        if let Some(mut resource) = normalize(db, &project, &entry)? {
            if resource["owner"] == db::get(db, "user")? {
                resource["paths"] = entry["paths"].clone();
                resource["nativeId"] = entry["nativeId"].clone();
            }
            return Ok(resource);
        }
    }
    let resource = governance::resource(db, id)?;
    governance::project(db, resource["projectId"].as_str().ok_or("Missing project")?)?;
    Ok(resource)
}

fn session_home(tool: &str) -> Result<PathBuf> {
    match tool {
        "codex" => native::codex_home(),
        "claude" => Ok(native::claude_home()?.join("projects")),
        "pi" => crate::pi_sessions::directory(),
        _ => Err("Unsupported session provider".into()),
    }
}

fn codex_home_location(home: &Path, path: &Path) -> Result<(PathBuf, PathBuf)> {
    let relative = path
        .strip_prefix(home)
        .map_err(|_| "Item path is outside its source")?;
    let home = home.canonicalize().map_err(history::native_read_error)?;
    let path = home.join(relative);
    Ok((home, path))
}

struct LocalSession<'a> {
    tool: &'a str,
    id: &'a str,
    path: PathBuf,
    size: usize,
    records: Vec<Value>,
    stamp: Option<crate::scan_cache::FileStamp>,
    scope: Option<PathBuf>,
    codex: Option<history::CodexSegmentIndex>,
    require_catalog_match: bool,
}

/// Resolve catalog history using the same native identity and source routing
/// as discovery. Codex may have moved the transcript to its archive.
fn resolve_session<'a>(
    db: &Connection,
    project: &Value,
    entry: &'a Value,
    allow_catalog_snapshot: bool,
) -> std::result::Result<LocalSession<'a>, SessionReadError> {
    let resource = &entry["resource"];
    let source =
        sources::for_resource(project, resource).ok_or("Connect this session's repository")?;
    if entry["path"] != source["path"] || entry["folderIdentity"] != source["folderIdentity"] {
        return Err(
            "The session's repository connection changed. Open the collection again.".into(),
        );
    }
    sources::validate(&source).map_err(|error| {
        if error == sources::SOURCE_UNAVAILABLE {
            SessionReadError::Unavailable(error)
        } else {
            SessionReadError::Rejected(error)
        }
    })?;
    let root = Path::new(
        source["path"]
            .as_str()
            .ok_or("Connect this session's repository")?,
    );
    let tool = resource["source"]
        .as_str()
        .ok_or("Missing session provider")?;
    let id = entry["nativeId"]
        .as_str()
        .ok_or("Missing native session identity")?;
    let path = Path::new(
        entry["paths"][0]
            .as_str()
            .ok_or("Native session unavailable")?,
    );
    let home = session_home(tool)?;
    // Trust the configured Codex home, including its alias. Validate the
    // transcript's path beneath the resolved home without following child links.
    let (home, path) = if tool == "codex" {
        codex_home_location(&home, path)?
    } else {
        (home, path.to_path_buf())
    };
    if !std::fs::symlink_metadata(&home)
        .map_err(history::native_read_error)?
        .is_dir()
    {
        return Err("Symlinked item locations are unavailable".into());
    }
    let mut codex = (tool == "codex").then(|| history::CodexSegmentIndex::new(&home));
    let (path, require_catalog_match) = match &mut codex {
        Some(index) if allow_catalog_snapshot => index.catalog_read_path(&path, id)?,
        Some(index) => (index.current_path(&path, id)?, false),
        None => (path, false),
    };
    if !history::is_session(&path)
        || tool == "claude" && path.file_stem().and_then(|stem| stem.to_str()) != Some(id)
        || tool == "codex"
            && !["sessions", "archived_sessions"]
                .iter()
                .any(|dir| path.starts_with(home.join(dir)))
    {
        return Err("The session's native identity changed. Open the collection again.".into());
    }
    crate::resource_commands::canonical_path(&home, &path)?;
    let stamp = crate::scan_cache::FileStamp::of(&path);
    let bytes = history::read_session(&path)?;
    let records = native::complete_records(&bytes).map_err(SessionReadError::Unavailable)?;
    let actual = history::session_identity(tool, &records)?;
    if actual != id || tool == "codex" && !history::eligible_codex_session(db, id, &records)? {
        return Err("The session's native identity changed. Open the collection again.".into());
    }
    let cwd = native::session_cwd(tool, &records).map_err(SessionReadError::Unavailable)?;
    let worktrees_home = worktrees::home()?;
    let sources = worktrees::session_sources(db, &source)?;
    let resolved =
        worktrees::SessionScope::new(db, &source, root, &sources, &worktrees_home)?.read_only();
    let checkout = resolved
        .for_session(tool, id, &cwd)?
        .ok_or("The session is no longer in this repository.")?;
    // A readable identity and cwd must pass attribution before a malformed
    // format can fall back to a stored snapshot.
    crate::session_translation::format(tool, &records).map_err(SessionReadError::Unavailable)?;
    Ok(LocalSession {
        tool,
        id,
        path,
        size: bytes.len(),
        records,
        stamp,
        scope: (!checkout.historical).then_some(checkout.scope),
        codex,
        require_catalog_match,
    })
}

pub(crate) fn live_session(
    db: &Connection,
    project: &Value,
    entry: &Value,
) -> std::result::Result<history::SessionSnapshot, SessionReadError> {
    let session = resolve_session(db, project, entry, true)?;
    let snapshot = history::session_snapshot(
        session.tool,
        &session.path,
        session.size,
        session.records,
        session.stamp,
        session.scope.as_deref(),
        session.codex.as_ref(),
    )?;
    // An unreadable tree could contain a newer generation. An exact
    // reconstruction is safe to show as the last cataloged snapshot.
    if session.require_catalog_match
        && entry["resource"]["files"] != json!(snapshot.content.manifest())
    {
        return Err(history::NATIVE_READ_UNAVAILABLE.into());
    }
    Ok(snapshot)
}

pub(crate) fn reading_session(
    db: &Connection,
    resource: &Value,
) -> std::result::Result<history::SessionSnapshot, SessionReadError> {
    let id = resource["resourceId"].as_str().ok_or("Missing session")?;
    let (project, entry) = local_entry(db, id)?.ok_or("Native session unavailable")?;
    if entry["resource"]["nativeSession"] != true || resource["owner"] != db::get(db, "user")? {
        return Err("Native session unavailable".into());
    }
    live_session(db, &project, &entry)
}

/// Project export also accepts archived and recoverable deleted projects.
/// Reuse its authorized project snapshot instead of opening an active project.
pub(crate) fn export_session(
    db: &Connection,
    project: &Value,
    resource: &Value,
) -> Result<Option<history::SessionSnapshot>> {
    if resource["owner"] != db::get(db, "user")? {
        return Ok(None);
    }
    let id = resource["resourceId"].as_str().ok_or("Missing session")?;
    let project_id = project["id"].as_str().ok_or("Missing project")?;
    let entry = db::rows(
        db,
        "SELECT value FROM local_resources WHERE id=? AND project=?",
        &[&id, &project_id],
    )?
    .into_iter()
    .next()
    .ok_or("The session catalog changed. Try exporting again.")?;
    if entry["resource"]["nativeSession"] != true {
        return Err("The session catalog changed. Try exporting again.".into());
    }
    match live_session(db, project, &entry) {
        Ok(snapshot) => Ok(Some(snapshot)),
        Err(SessionReadError::Unavailable(_)) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// A previously discovered file manifest can key the in-memory conversation
/// cache only while the original and its ancestry are still the same.
pub(crate) fn unchanged_session_manifest(db: &Connection, resource: &Value) -> Result<bool> {
    Ok(unchanged_session_file(db, resource)?.is_some())
}

pub(crate) struct DiscoveredSessionFile {
    pub(crate) path: PathBuf,
    pub(crate) stamp: crate::scan_cache::FileStamp,
    pub(crate) raw_hash: Option<String>,
}

/// Return the observed native file only after validating its original scan,
/// repository attribution and complete ancestor set against the current scope.
pub(crate) fn unchanged_session_file(
    db: &Connection,
    resource: &Value,
) -> Result<Option<DiscoveredSessionFile>> {
    use crate::scan_cache::{self, FileStamp};
    let id = resource["resourceId"].as_str().ok_or("Missing session")?;
    let Some((project, entry)) = local_entry(db, id)? else {
        return Ok(None);
    };
    if entry["resource"]["nativeSession"] != true || resource["owner"] != db::get(db, "user")? {
        return Ok(None);
    }
    let Some(source) = sources::for_resource(&project, &entry["resource"]) else {
        return Ok(None);
    };
    sources::validate(&source)?;
    if entry["path"] != source["path"] || entry["folderIdentity"] != source["folderIdentity"] {
        return Ok(None);
    }
    let Some(root) = source["path"].as_str().map(Path::new) else {
        return Ok(None);
    };
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let tool = resource["source"]
        .as_str()
        .ok_or("Missing session provider")?;
    let Some(path) = entry["paths"][0].as_str().map(Path::new) else {
        return Ok(None);
    };
    let home = session_home(tool)?;
    // Scan-cache keys and dependency paths use the original, configured spelling.
    if tool == "codex" {
        let (canonical_home, canonical_path) = codex_home_location(&home, path)?;
        crate::resource_commands::canonical_path(&canonical_home, &canonical_path)?;
    } else {
        crate::resource_commands::canonical_path(&home, path)?;
    }
    let Some(stamp) = FileStamp::of(path) else {
        return Ok(None);
    };
    let key = scan_cache::session_key(&source, &root, tool, path);
    let Some(known) = scan_cache::load_session(db, &key)? else {
        return Ok(None);
    };
    if entry["nativeId"] != known.id
        || (tool == "claude" && path.file_stem().and_then(|name| name.to_str()) != Some(&known.id))
        || resource["files"] != json!(known.files)
        || !known.stamps_match(path, &stamp)
    {
        return Ok(None);
    }
    let worktrees_home = worktrees::home()?;
    let sources = worktrees::session_sources(db, &source)?;
    let resolved =
        worktrees::SessionScope::new(db, &source, &root, &sources, &worktrees_home)?.read_only();
    let Some(checkout) = resolved.for_session(tool, &known.id, &known.cwd)? else {
        return Ok(None);
    };
    if resolved.cache_scope()? != known.topology {
        return Ok(None);
    }
    if tool == "codex" {
        // Import recovery can change eligibility while the file is unchanged.
        if !crate::codex_import::attempts(db)?.is_empty() {
            return Ok(None);
        }
        let index = history::CodexSegmentIndex::new(&home);
        if index.current_path(path, &known.id)? != path || !known.ancestors_match(&index, &checkout)
        {
            return Ok(None);
        }
    }
    Ok(Some(DiscoveredSessionFile {
        path: path.to_path_buf(),
        stamp,
        raw_hash: known.raw_hash,
    }))
}

pub(crate) struct LocalLaunchFolder {
    pub path: PathBuf,
    pub context_path: PathBuf,
}

/// The folder an own native session's CLI resumes from, while that folder
/// still routes to the session's source: the connected folder, a folder inside
/// it or a registered Git worktree. Otherwise the session's own checkout.
/// Copies and teammate sessions have no such folder; Orka writes them for the
/// connected folder.
pub(crate) fn launch_folder(
    db: &Connection,
    resource: &Value,
    snapshot_records: Option<&[Value]>,
) -> Result<Option<LocalLaunchFolder>> {
    if resource["kind"] != "session" || resource["owner"] != db::get(db, "user")? {
        return Ok(None);
    }
    let id = resource["resourceId"].as_str().ok_or("Missing resource")?;
    let Some((project, entry)) = local_entry(db, id)? else {
        return Ok(None);
    };
    if entry["resource"]["nativeSession"] != true {
        return Ok(None);
    }
    let session = resolve_session(db, &project, &entry, false)?;
    // A removed worktree only keeps its attribution; its folder is gone.
    let Some(checkout) = session.scope else {
        return Ok(None);
    };
    let source = sources::for_resource(&project, &entry["resource"])
        .ok_or("Connect this session's repository")?;
    let root = Path::new(source["path"].as_str().ok_or("Missing source")?);
    let sources = worktrees::session_sources(db, &source)?;
    let worktrees_home = worktrees::home()?;
    let routes =
        worktrees::SessionScope::new(db, &source, root, &sources, &worktrees_home)?.read_only();
    let records = snapshot_records.unwrap_or(&session.records);
    let preferred =
        crate::session_translation::resume_cwd(session.tool, records).and_then(|folder| {
            let route = routes.checkout_scope(&folder)?;
            if !folder.is_dir() || route.historical {
                return None;
            }
            let context_path = folder
                .strip_prefix(&route.scope)
                .map_or_else(|_| root.to_path_buf(), |relative| root.join(relative));
            Some(LocalLaunchFolder {
                path: folder.components().collect(),
                context_path,
            })
        });
    Ok(preferred.or_else(|| {
        checkout.is_dir().then(|| LocalLaunchFolder {
            path: checkout.components().collect(),
            context_path: root.to_path_buf(),
        })
    }))
}

pub fn native_binding(db: &Connection, resource: &Value) -> Result<Option<Value>> {
    if resource["kind"] != "session" || resource["owner"] != db::get(db, "user")? {
        return Ok(None);
    }
    let id = resource["resourceId"].as_str().ok_or("Missing resource")?;
    let Some((project, entry)) = local_entry(db, id)? else {
        return Ok(None);
    };
    if entry["resource"]["nativeSession"] == true {
        let session = resolve_session(db, &project, &entry, false)?;
        return Ok(Some(
            json!({"base":resource,"nativeId":session.id,"paths":[session.path]}),
        ));
    }
    let source =
        sources::for_resource(&project, resource).ok_or("Connect this session's repository")?;
    sources::validate(&source)?;
    let Some(native_id) = entry["nativeId"].as_str() else {
        return Ok(None);
    };
    let path = Path::new(
        entry["paths"][0]
            .as_str()
            .ok_or("Native session unavailable")?,
    );
    let home = if resource["source"] == "codex" {
        crate::native::codex_home()?
    } else if resource["source"] == "pi" {
        crate::pi_sessions::directory()?
    } else {
        crate::native::claude_home()?
    };
    if !path
        .canonicalize()
        .map_err(|e| e.to_string())?
        .starts_with(home.canonicalize().map_err(|e| e.to_string())?)
    {
        return Err("This session uses a different native home. Open the collection again.".into());
    }
    let bytes = if resource["source"] == "codex" || resource["source"] == "pi" {
        crate::history::read_session(path)?
    } else {
        std::fs::read(path).map_err(|e| e.to_string())?
    };
    let records = crate::native::complete_records(&bytes)?;
    let (actual, cwd, _) = crate::native::session_info(
        resource["source"].as_str().ok_or("Missing provider")?,
        &records,
    )?;
    if actual != native_id
        || !cwd.starts_with(Path::new(source["path"].as_str().ok_or("Missing source")?))
    {
        return Err("The session's native identity changed. Open the collection again.".into());
    }
    Ok(Some(
        json!({"base":resource,"nativeId":native_id,"paths":entry["paths"]}),
    ))
}
