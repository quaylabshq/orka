//! Live reads only active identities. A provider change can discover a new
//! identity, but appending another line to a known transcript cannot.
use super::*;
use crate::{indexer, local_resources, native, projects};
use std::{collections::HashSet, fs::File, time::Duration};

type Sessions = HashSet<(String, String)>;

#[derive(Clone, Default)]
struct Providers {
    registry: Option<HashSet<String>>,
    writers: HashSet<String>,
}

#[derive(Default)]
struct Directory {
    providers: Providers,
    busy: bool,
    pending: Option<Change>,
    waiting: bool,
    appended: HashMap<(String, String), PathBuf>,
    unrelated: Sessions,
    missing: Sessions,
    watching: HashSet<String>,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Change {
    pub registry: bool,
    pub transcript: bool,
}

type Job = Arc<Mutex<Directory>>;
type Directories = HashMap<Scope, Job>;
static DIRECTORIES: LazyLock<Mutex<Directories>> = LazyLock::new(Mutex::default);

fn directories() -> MutexGuard<'static, Directories> {
    DIRECTORIES.lock().unwrap_or_else(|e| e.into_inner())
}

fn state(job: &Job) -> MutexGuard<'_, Directory> {
    job.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn reset() {
    directories().clear();
}

fn directory(scope: &Scope) -> Job {
    directories().entry(scope.clone()).or_default().clone()
}

fn current(scope: &Scope, job: &Job) -> bool {
    directories()
        .get(scope)
        .is_some_and(|entry| Arc::ptr_eq(entry, job))
}

// A process existence check avoids launching a command for each hook.
fn running(pid: u64) -> bool {
    #[cfg(unix)]
    {
        let Ok(pid) = libc::pid_t::try_from(pid) else {
            return false;
        };
        // SAFETY: only positive process IDs are used. Signal zero checks existence.
        pid > 0 && unsafe { libc::kill(pid, 0) } == 0
    }
    #[cfg(windows)]
    {
        u32::try_from(pid).is_ok_and(crate::windows_platform::process_alive)
    }
}

fn hook_running(row: &Value) -> bool {
    row["ended"] != true && row["pid"].as_u64().is_some_and(running)
}

fn hooks(db: &Connection, project: &str) -> Result<Sessions> {
    let rows = db::rows(
        db,
        "SELECT json_set(value,'$.nativeId',native_id) FROM active
         WHERE json_extract(value,'$.project')=?
           AND json_extract(value,'$.source') IN ('claude','codex')",
        &[&project],
    )?;
    Ok(rows
        .iter()
        .filter(|row| hook_running(row))
        .filter_map(|row| {
            Some((
                row["source"].as_str()?.into(),
                row["nativeId"].as_str()?.into(),
            ))
        })
        .collect())
}

pub(super) fn observed(scope: &Scope, db: &Connection, tool: &str, id: &str) -> Option<bool> {
    let mut fallback = None;
    if tool == "codex" {
        fallback = live_runtime::active(tool, id).ok();
        if fallback == Some(true) || writer_path(id).is_some_and(|p| p.is_file()) {
            return fallback;
        }
    } else if let Some(cache) = DIRECTORIES.lock().ok()?.get(scope).cloned() {
        if let Some(known) = &cache.lock().ok()?.providers.registry {
            return Some(known.contains(id));
        }
    }
    let rows = db::rows(db, "SELECT value FROM active WHERE native_id=?", &[&id]).ok()?;
    let Some(row) = rows.first() else {
        return fallback;
    };
    if row["project"] != scope.project || row["source"] != tool || row["pid"].is_null() {
        return fallback;
    }
    Some(hook_running(row))
}

pub(super) fn writer_path(id: &str) -> Option<PathBuf> {
    Uuid::parse_str(id).ok()?;
    Some(
        native::codex_home()
            .ok()?
            .join("thread-writer-locks")
            .join(format!("{id}.lock")),
    )
}

fn writers() -> HashSet<String> {
    let Ok(home) = native::codex_home() else {
        return HashSet::new();
    };
    let Ok(files) = std::fs::read_dir(home.join("thread-writer-locks")) else {
        return HashSet::new();
    };
    files
        .flatten()
        .filter_map(|file| {
            let name = file.file_name();
            let id = name.to_str()?.strip_suffix(".lock")?;
            (file.file_type().ok()?.is_file() && live_runtime::active("codex", id).unwrap_or(false))
                .then(|| id.to_owned())
        })
        .collect()
}

impl Providers {
    fn sessions(&self, db: &Connection, scope: &Scope) -> Result<Sessions> {
        let mut active = hooks(db, &scope.project)?;
        active.retain(|(tool, id)| {
            if tool == "claude" {
                self.registry.is_none()
            } else {
                !writer_path(id).is_some_and(|path| path.is_file())
                    || live_runtime::active(tool, id).unwrap_or(false)
            }
        });
        active.extend(
            self.writers
                .iter()
                .filter(|id| live_runtime::active("codex", id).unwrap_or(false))
                .map(|id| ("codex".into(), id.clone())),
        );
        active.extend(
            self.registry
                .iter()
                .flatten()
                .map(|id| ("claude".into(), id.clone())),
        );
        Ok(active)
    }
}

fn open_hosts(scope: &Scope, project: &Value) -> Result<Vec<Arc<Host>>> {
    Ok(hosts()?
        .values()
        .filter(|host| {
            host.scope == *scope
                && sources::select(project, host.source["sourceId"].as_str()).is_ok_and(|source| {
                    source["path"] == host.source["path"]
                        && source["folderIdentity"] == host.source["folderIdentity"]
                })
        })
        .cloned()
        .collect())
}

fn candidates(db: &Connection, project: Option<&str>, active: &Sessions) -> Result<Vec<Value>> {
    if active.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<_> = active.iter().map(|(_, id)| id).collect();
    db::rows(
        db,
        "SELECT json_object('id',id,'project',project,'source',json_extract(value,'$.resource.source'),
          'native',json_extract(value,'$.nativeId'))
         FROM local_resources WHERE (?1 IS NULL OR project=?1) AND json_valid(value)
         AND json_extract(value,'$.resource.kind')='session'
         AND json_extract(value,'$.nativeId') IN (SELECT value FROM json_each(?2))",
        &[&project, &json!(ids).to_string()],
    )
}

fn read(
    db: &Connection,
    project: &Value,
    scope: &Scope,
    providers: &Providers,
    pending: bool,
) -> Result<Value> {
    let mut active = providers.sessions(db, scope)?;
    let mut open = Vec::new();
    for host in open_hosts(scope, project)? {
        let Ok(mut entry) = host.summary() else {
            continue;
        };
        let controlled = host.controlled_id();
        let key = (
            host.tool.clone(),
            controlled.clone().unwrap_or_else(|| host.native.clone()),
        );
        let listed = active.remove(&key);
        if controlled.is_none() && entry["waitingForRelease"] != true {
            let running = observed(scope, db, &host.tool, &host.native)
                .unwrap_or(listed || entry["running"] == true);
            entry["running"] = json!(running);
        }
        if entry["running"] == true {
            open.push(entry);
        }
    }
    let mut sessions = Vec::new();
    for row in candidates(db, Some(&scope.project), &active)? {
        let key = (
            field(&row, "source")?.to_owned(),
            field(&row, "native")?.to_owned(),
        );
        if !active.contains(&key) {
            continue;
        }
        let id = field(&row, "id")?;
        let Ok((resource, entry)) = local_resources::live_entry(db, project, id) else {
            continue;
        };
        if !transcript::usable(&resource, &scope.account)
            || resource["resourceId"] != id
            || entry["nativeId"] != key.1
            || resource["source"] != key.0
        {
            continue;
        }
        active.remove(&key);
        sessions.push(
            json!({"resourceId":id,"source":resource["source"],"title":resource["title"],
            "updatedAt":resource["updatedAt"],"observed":true}),
        );
    }
    Ok(
        json!({"sessions":sessions,"open":open,"errors":[],"refreshPending":pending,"sharedDesktop":cfg!(target_os = "macos")}),
    )
}

fn manual_refresh(job: &Job) -> Change {
    state(job).unrelated.clear();
    Change {
        registry: true,
        transcript: true,
    }
}

pub(super) async fn discover(scope: Scope, refresh: bool) -> Result<Value> {
    let job = directory(&scope);
    if refresh {
        let change = manual_refresh(&job);
        schedule(&scope, job.clone(), change);
    }
    blocking(move || {
        let (providers, pending) = {
            let state = state(&job);
            (state.providers.clone(), state.busy || state.waiting)
        };
        let (db, project) = scope.open()?;
        read(&db, &project, &scope, &providers, pending)
    })
    .await
}

fn watch_writers(scope: &Scope, job: &Job, active: &HashSet<String>) {
    for id in active {
        if !state(job).watching.insert(id.clone()) {
            continue;
        }
        let weak = Arc::downgrade(job);
        let key = scope.clone();
        let native = id.clone();
        if !events::wait_release(id, move || {
            if let Some(job) = weak.upgrade() {
                let mut state = state(&job);
                state.watching.remove(&native);
                state.providers.writers.remove(&native);
                drop(state);
                schedule(&key, job, Change::default());
            }
        }) {
            state(job).watching.remove(id);
        }
    }
}

// Build this index lazily on the background path for accounts using Live.
fn ensure_index(db: &Connection) -> Result<()> {
    db.busy_timeout(Duration::ZERO).map_err(|e| e.to_string())?;
    db.execute_batch(
        "CREATE INDEX IF NOT EXISTS live_session_lookup
        ON local_resources(json_extract(value,'$.nativeId'),project)
        WHERE json_valid(value) AND json_extract(value,'$.resource.kind')='session'",
    )
    .map_err(|e| e.to_string())
}

fn refresh(scope: &Scope, job: &Job, change: Change) -> Result<()> {
    let (db, project) = scope.open()?;
    let mut providers = state(job).providers.clone();
    let active = writers();
    if !current(scope, job) {
        return Ok(());
    }
    // Notify before any catalog work or provider subprocess. Even if the
    // registry is unavailable, already indexed writers can open immediately.
    if providers.writers != active {
        providers.writers = active;
        state(job).providers = providers.clone();
        events::tell(scope, "catalog");
    }
    // This optimization is optional when another transaction holds the DB.
    let local = open_hosts(scope, &project)?;
    if change.registry && current(scope, job) {
        let registry = live_runtime::registered_sessions().ok();
        if current(scope, job) && providers.registry != registry {
            providers.registry = registry;
            state(job).providers = providers.clone();
            events::tell(scope, "catalog");
            for host in &local {
                if host.tool == "claude" && host.controlled_id().is_none() {
                    host.signal();
                }
            }
        }
    }
    let _ = ensure_index(&db);
    let retry = relevant_append(&db, &project, job)? || change.transcript;
    reconcile_entries(scope, job, &db, &providers, &local, retry)
}

// Prefix routing uses the same worktree resolver as the library. Keep
// unindexed sessions in other checkouts from rescanning this project on each turn.
fn relevant_append(db: &Connection, project: &Value, job: &Job) -> Result<bool> {
    let updates = std::mem::take(&mut state(job).appended);
    let mut retry = false;
    for (key, path) in updates {
        if !state(job).missing.contains(&key) {
            continue;
        }
        let Some((id, cwd)) = crate::history::session_route_prefix(&path, &key.0) else {
            continue;
        };
        if id.as_deref() != Some(key.1.as_str()) {
            continue;
        }
        let home = crate::worktrees::home()?;
        let mut related = false;
        for source in sources::views(project) {
            let Some(root) = source["path"].as_str() else {
                continue;
            };
            let all = crate::worktrees::session_sources(db, &source)?;
            let lookup = crate::worktrees::SessionScope::new(
                db,
                &source,
                std::path::Path::new(root),
                &all,
                &home,
            )?
            .read_only();
            if lookup.for_session(&key.0, &key.1, &cwd)?.is_some() {
                related = true;
                break;
            }
        }
        if related {
            retry = true;
        } else {
            state(job).unrelated.insert(key);
        }
    }
    Ok(retry)
}

fn reconcile_entries(
    scope: &Scope,
    job: &Job,
    db: &Connection,
    providers: &Providers,
    local: &[Arc<Host>],
    retry: bool,
) -> Result<()> {
    let mut missing = providers.sessions(db, scope)?;
    let mut relevant = HashSet::new();
    // An active ID already indexed in another project is not new work here.
    // Only project-scoped rows are ever resolved into list entries.
    for row in candidates(db, None, &missing)? {
        let key = (
            field(&row, "source")?.to_owned(),
            field(&row, "native")?.to_owned(),
        );
        missing.remove(&key);
        if row["project"] == scope.project && providers.writers.contains(&key.1) {
            relevant.insert(key.1);
        }
    }
    for host in local {
        if let Some(native) = host.controlled_id() {
            missing.remove(&(host.tool.clone(), native));
        }
    }
    watch_writers(scope, job, &relevant);
    let scan = state(job).needs_scan(missing, retry);
    if !scan || !current(scope, job) {
        return Ok(());
    }
    let Some(_lock) = acquire(scope, job)? else {
        return Ok(());
    };
    if !current(scope, job) {
        return Ok(());
    }
    let (db, project) = scope.open()?;
    indexer::discover_library(&db, &project, "session")?;
    let active = providers.sessions(&db, scope)?;
    for row in candidates(&db, Some(&scope.project), &active)? {
        let key = (
            field(&row, "source")?.to_owned(),
            field(&row, "native")?.to_owned(),
        );
        state(job).missing.remove(&key);
        if providers.writers.contains(&key.1) {
            relevant.insert(key.1);
        }
    }
    watch_writers(scope, job, &relevant);
    Ok(())
}

// Never let a workspace sync stall registry updates. Only the OS waiter
// holds the descriptor. A disconnected account drops its directory, so a
// late unlock cannot start work in a new account.
fn acquire(scope: &Scope, job: &Job) -> Result<Option<File>> {
    if state(job).waiting {
        return Ok(None);
    }
    if let Some(lock) = projects::try_lock()? {
        return Ok(Some(lock));
    }
    let key = scope.clone();
    let weak = Arc::downgrade(job);
    state(job).waiting = true;
    wait_for_workspace(move |released| {
        let Some(job) = weak.upgrade() else { return };
        state(&job).waiting = false;
        if !current(&key, &job) {
            return;
        }
        if released {
            schedule(
                &key,
                job,
                Change {
                    transcript: true,
                    registry: false,
                },
            );
        } else {
            events::tell(&key, "catalog");
        }
    })
    .inspect_err(|_| state(job).waiting = false)?;
    Ok(None)
}

fn wait_for_workspace(ready: impl FnOnce(bool) + Send + 'static) -> Result<()> {
    let file = projects::discovery_lock_file()?;
    std::thread::Builder::new()
        .name("live-workspace-lock".into())
        .spawn(move || {
            let released = fs2::FileExt::lock_exclusive(&file).is_ok();
            drop(file);
            ready(released);
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
pub(super) fn reconcile(scope: &Scope) -> Result<()> {
    refresh(
        scope,
        &directory(scope),
        Change {
            registry: true,
            transcript: true,
        },
    )
}

pub(super) fn subscribe(scope: &Scope) {
    directory(scope);
}

pub(super) fn invalidate(scope: &Scope, change: Change) {
    let job = directories().get(scope).cloned();
    if let Some(job) = job {
        schedule(scope, job, change);
    }
}

// The initial record may only describe transport. A later append can supply
// the first usable message without creating a new file or changing the registry.
fn transcript_id(path: &std::path::Path) -> Option<(&'static str, &str)> {
    if path.extension()? != "jsonl" {
        return None;
    }
    let stem = path.file_stem()?.to_str()?;
    let (tool, id) = if stem.starts_with("rollout-") {
        ("codex", stem.get(stem.len().checked_sub(36)?..)?)
    } else {
        ("claude", stem)
    };
    Uuid::parse_str(id).ok()?;
    Some((tool, id))
}

pub(super) fn appended(scope: &Scope, paths: &[PathBuf]) {
    let Some(job) = directories().get(scope).cloned() else {
        return;
    };
    for path in paths {
        let Some((tool, id)) = transcript_id(path) else {
            continue;
        };
        let (unresolved, known) = {
            let state = state(&job);
            (
                state.missing.contains(&(tool.into(), id.into())),
                state.providers.writers.contains(id),
            )
        };
        if unresolved {
            state(&job)
                .appended
                .insert((tool.into(), id.into()), path.clone());
            schedule(scope, job, Change::default());
            return;
        }
        // Reopening an existing lock does not necessarily modify the file.
        if tool == "codex" && !known && live_runtime::active(tool, id).unwrap_or(false) {
            schedule(scope, job, Change::default());
            return;
        }
    }
}

impl Directory {
    fn needs_scan(&mut self, mut missing: Sessions, retry: bool) -> bool {
        self.unrelated.retain(|key| missing.contains(key));
        missing.retain(|key| !self.unrelated.contains(key));
        let scan = !missing.is_empty() && (retry || !missing.is_subset(&self.missing));
        self.missing = missing;
        scan
    }

    fn request(&mut self, change: Change) -> bool {
        let pending = self.pending.get_or_insert_with(Change::default);
        pending.registry |= change.registry;
        pending.transcript |= change.transcript;
        !std::mem::replace(&mut self.busy, true)
    }
}

fn schedule(scope: &Scope, job: Job, change: Change) {
    if !state(&job).request(change) {
        return;
    }
    let scope = scope.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            // One trailing batch per burst. No timer runs without an event.
            tokio::time::sleep(Duration::from_millis(150)).await;
            if !current(&scope, &job) {
                break;
            }
            let change = state(&job).pending.take().unwrap_or_default();
            let key = scope.clone();
            let task = job.clone();
            let _ = blocking(move || refresh(&key, &task, change)).await;
            if !current(&scope, &job) {
                break;
            }
            let pending = {
                let mut state = state(&job);
                state.busy = state.pending.is_some();
                state.busy
            };
            events::tell(&scope, "catalog");
            if !pending {
                break;
            }
        }
    });
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::tests::Fixture;
    use notify::event::{CreateKind, DataChange, EventKind, ModifyKind};

    fn scope(f: &Fixture) -> Scope {
        Scope {
            account: db::get(&f.db, "user").unwrap().as_str().unwrap().into(),
            origin: "http://127.0.0.1:1".into(),
            project: f.project["id"].as_str().unwrap().into(),
            device: "fixture".into(),
            profile: "fixture".into(),
        }
    }

    #[test]
    fn running_only_does_not_read_history_or_cross_project_and_account_boundaries() {
        let f = Fixture::new();
        let scope = scope(&f);
        let save = |project: &str, title: &str, owner: &str, hidden: bool| {
            let native = Uuid::new_v4().to_string();
            let id = Uuid::new_v4().to_string();
            db::upsert(&f.db,"local_resources",&id,project,&json!({
                "projectId":project,"nativeId":native,"path":f.root,"owner":owner,
                "resource":{"resourceId":id,"kind":"session","source":"claude","nativeSession":true,
                    "files":[],"title":title,"access":{"mode":if hidden {"hidden"} else {"open"}}}
            })).unwrap();
            native
        };
        let active = save(&scope.project, "Active", &scope.account, false);
        let denied = save(&scope.project, "Denied", "another account", false);
        let hidden = save(&scope.project, "Hidden", &scope.account, true);
        let outside = save(
            &Uuid::new_v4().to_string(),
            "Outside",
            &scope.account,
            false,
        );
        let stale = save(&scope.project, "Stopped", &scope.account, false);
        let tx = f.db.unchecked_transaction().unwrap();
        for _ in 0..1_000 {
            save(&scope.project, "Inactive", &scope.account, false);
        }
        tx.commit().unwrap();
        ensure_index(&f.db).unwrap();
        for (id, pid) in [(&active, std::process::id()), (&stale, u32::MAX)] {
            f.db.execute(
                "INSERT INTO active VALUES(?,?)",
                rusqlite::params![
                    id,
                    json!({"project":scope.project,"source":"claude","pid":pid}).to_string()
                ],
            )
            .unwrap();
        }
        let start = std::time::Instant::now();
        let list = read(&f.db, &f.project, &scope, &Providers::default(), true).unwrap();
        eprintln!(
            "Read running rows beside 1000 inactive sessions in {:?}",
            start.elapsed()
        );
        assert_eq!(list["sessions"].as_array().unwrap().len(), 1);
        assert_eq!(list["sessions"][0]["title"], "Active");
        assert!(list["refreshPending"].as_bool().unwrap());
        assert!(!list.to_string().contains(&active));
        let providers = Providers {
            registry: Some(HashSet::from([denied, hidden, outside])),
            ..Providers::default()
        };
        let updated = read(&f.db, &f.project, &scope, &providers, false).unwrap();
        assert_eq!(updated["sessions"], json!([]));
        let count: i64 =
            f.db.query_row("SELECT count(*) FROM local_resources", [], |r| r.get(0))
                .unwrap();
        assert_eq!(count, 1005);
    }

    #[test]
    fn release_wakes_an_unopened_writer_without_a_file_change() {
        let f = Fixture::new();
        let scope = scope(&f);
        let id = Uuid::new_v4().to_string();
        let path = writer_path(&id).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = std::fs::File::create(path).unwrap();
        fs2::FileExt::lock_exclusive(&file).unwrap();
        let providers = Providers {
            writers: writers(),
            ..Providers::default()
        };
        assert_eq!(observed(&scope, &f.db, "codex", &id), Some(true));
        let (tx, rx) = std::sync::mpsc::channel();
        assert!(events::wait_release(&id, move || {
            let _ = tx.send(());
        }));
        assert!(rx.try_recv().is_err());
        drop(file);
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(observed(&scope, &f.db, "codex", &id), Some(false));
        assert!(providers.sessions(&f.db, &scope).unwrap().is_empty());
    }

    #[test]
    fn append_after_initial_record_queues_only_missing_transcripts_during_scan() {
        let f = Fixture::new();
        let scope = scope(&f);
        let job = directory(&scope);
        let id = Uuid::new_v4().to_string();
        for (tool, name) in [
            ("claude", format!("{id}.jsonl")),
            ("codex", format!("rollout-2026-12-19T07-34-20-{id}.jsonl")),
        ] {
            let path = f.root.join(name);
            let records = |cwd: &std::path::Path| {
                if tool == "claude" {
                    native::encode(&[
                        json!({"type":"api-request-route"}),
                        json!({"type":"user","sessionId":id,"cwd":cwd,"message":{"role":"user","content":"First prompt"}}),
                    ])
                } else {
                    native::encode(&[
                        json!({"type":"session_meta","payload":{"id":id,"cwd":cwd,"source":"cli"}}),
                    ])
                }
            };
            // The initial scan has already consumed its triggering event.
            state(&job).busy = true;
            state(&job).missing.insert((tool.into(), id.clone()));
            appended(
                &scope,
                &[PathBuf::from(format!("{}.jsonl", Uuid::new_v4()))],
            );
            assert!(state(&job).pending.is_none());
            appended(&scope, std::slice::from_ref(&path));
            assert!(state(&job).pending.take().is_some());
            std::fs::write(&path, records(&f.root)).unwrap();
            assert!(relevant_append(&f.db, &f.project, &job).unwrap());
            let elsewhere = tempfile::tempdir().unwrap();
            std::fs::write(&path, records(elsewhere.path())).unwrap();
            appended(&scope, std::slice::from_ref(&path));
            assert!(!relevant_append(&f.db, &f.project, &job).unwrap());
            assert!(state(&job).unrelated.contains(&(tool.into(), id.clone())));
            assert!(state(&job).pending.take().is_some());
            state(&job).missing.clear();
            appended(&scope, &[path]);
            assert!(state(&job).pending.is_none());
        }
        directories().remove(&scope);
        invalidate(&scope, Change::default());
        assert!(!current(&scope, &job));
    }

    #[test]
    fn wait_for_other_projects_sync_or_cancel_when_account_changes() {
        let f = Fixture::new();
        let scope = scope(&f);
        let job = directory(&scope);
        let lock = projects::try_lock_scope(Some(&Uuid::new_v4().to_string()))
            .unwrap()
            .unwrap();
        assert!(projects::try_lock().unwrap().is_none());
        assert!(acquire(&scope, &job).unwrap().is_none());
        assert!(state(&job).waiting);
        // Registry invalidations stay schedulable for other active sessions.
        assert!(state(&job).request(Change {
            registry: true,
            transcript: false
        }));
        assert!(acquire(&scope, &job).unwrap().is_none());
        let weak = Arc::downgrade(&job);
        directories().remove(&scope);
        drop(job);
        assert!(weak.upgrade().is_none());
        let (tx, rx) = std::sync::mpsc::channel();
        wait_for_workspace(move |released| tx.send(released).unwrap()).unwrap();
        assert!(rx.try_recv().is_err());
        drop(lock);
        assert!(rx.recv_timeout(Duration::from_secs(2)).unwrap());
        assert!(!directories().contains_key(&scope));
    }

    #[test]
    fn manual_refresh_retries_an_unindexed_active_identity() {
        let job = Job::default();
        let key = ("claude".to_owned(), Uuid::new_v4().to_string());
        let active = Sessions::from([key.clone()]);
        assert!(state(&job).needs_scan(active.clone(), false));
        assert!(!state(&job).needs_scan(active.clone(), false));
        let change = manual_refresh(&job);
        assert!(state(&job).needs_scan(active.clone(), change.transcript));
        assert!(!state(&job).needs_scan(active.clone(), false));
        state(&job).unrelated.insert(key);
        assert!(!state(&job).needs_scan(active, true));
        assert!(!state(&job).needs_scan(Sessions::new(), true));
    }

    #[test]
    fn appends_are_not_discovery_and_bursts_are_coalesced() {
        let event = |kind, path: &str| notify::Event::new(kind).add_path(path.into());
        let append = EventKind::Modify(ModifyKind::Data(DataChange::Content));
        let create = EventKind::Create(CreateKind::File);
        assert!(events::catalog_change(&event(append, "file.jsonl")).is_none());
        assert!(events::catalog_change(&event(append, "registry.json")).is_none());
        let mut state = Directory::default();
        assert!(state.request(events::catalog_change(&event(create, "file.jsonl")).unwrap()));
        for _ in 0..100 {
            assert!(
                !state.request(events::catalog_change(&event(create, "registry.json")).unwrap())
            );
        }
        let pending = state.pending.unwrap();
        assert!(pending.registry && pending.transcript);
    }
}
