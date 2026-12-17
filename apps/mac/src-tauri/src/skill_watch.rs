//! A checkout can restore tracked skills without changing the team feed.
//! Treat Git events as hints only. Resolve the current connected sources
//! again and never scan or publish unrelated changes in response.
use crate::{
    db::{self, Result},
    git_watch::Watches,
    onboarding::discovery::git_directories,
    projects,
    resource_commands::move_to_global,
    sources,
    sync_queue::SyncQueue,
};
use rusqlite::Connection;
use serde_json::Value;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{sync::watch, time::Instant};

const REFRESH: Duration = Duration::from_secs(5);

pub(crate) async fn run(mut stopped: watch::Receiver<bool>) {
    let mut watches = Watches::checkouts();
    let mut refresh = Instant::now();
    let mut pending = BTreeSet::new();
    while !*stopped.borrow() {
        let changes = tokio::select! {
            _ = stopped.changed() => return,
            changes = watches.changes_until(refresh) => changes,
        };
        if let Some(changes) = changes {
            pending.extend(changes);
        } else {
            refresh = Instant::now() + REFRESH;
        }
        // A failed watch or unavailable cache still has the regular sync.
        let _ = check(&mut watches, &mut pending, &stopped).await;
    }
}

fn directory(source: &Value) -> Option<PathBuf> {
    let root = Path::new(source["path"].as_str()?);
    git_directories(root).map(|(dir, _)| dir)
}

pub(crate) async fn check(
    watches: &mut Watches,
    pending: &mut BTreeSet<PathBuf>,
    stopped: &watch::Receiver<bool>,
) -> Result<()> {
    let scope = db::CacheScope::current()?;
    let mut db = scope.open()?;
    let user = db::get(&db, "user")?;
    let owner = user.as_str().unwrap_or_default();
    if owner.is_empty()
        || crate::onboarding::snapshot(&db)?["active"] == true
        || crate::onboarding::sync_running()?
    {
        watches.refresh(std::iter::empty());
        pending.clear();
        return Ok(());
    }
    // The partial index on installed bindings keeps the idle refresh independent
    // of the number of sessions. Only watch sources with a writable installation.
    let installed = db::rows(
        &db,
        &format!(
            "SELECT json_object('project',json(p.value),'sourceId',s.source)
             FROM (SELECT DISTINCT project, json_extract(value,'$.globalSkillSourceId') AS source
                   FROM bindings WHERE json_valid(value) AND json_extract(value,'$.globalSkillInstalled')=1
                   AND coalesce(json_extract(value,'$.globalSkillReadOnly'),0)=0) s
             JOIN (SELECT id,value FROM projects WHERE {}) p ON p.id=s.project",
            projects::ACTIVE
        ),
        &[],
    )?;
    let mut dirs = BTreeSet::new();
    let mut changed = Vec::new();
    for item in installed {
        let project = &item["project"];
        if project["knowledgeRole"] == "consumer" {
            continue;
        }
        let Ok(source) = sources::select(project, item["sourceId"].as_str()) else {
            continue;
        };
        if let Some(dir) = directory(&source) {
            if pending.contains(&dir) {
                changed.push((dir.clone(), source));
            }
            dirs.insert(dir);
        }
    }
    watches.refresh(dirs.iter().map(PathBuf::as_path));
    pending.clear();
    if changed.is_empty() || SyncQueue::service_unavailable(&db, SyncQueue::now())? {
        return Ok(());
    }
    for (dir, source) in changed {
        if *stopped.borrow() {
            break;
        }
        let Some(id) = source["id"].as_str() else {
            continue;
        };
        if dir.join("index.lock").exists() || projects::foreground_waiting()? {
            pending.insert(dir);
            continue;
        }
        // A running pass may have checked this checkout before the Git
        // event. A waiting job will see it when its own schedule permits.
        if SyncQueue::queued(&db, id)? {
            if SyncQueue::running(&db, id)? {
                pending.insert(dir);
            }
            continue;
        }
        if reconcile(&mut db, &scope, owner, &source, &dir, stopped).await? {
            pending.insert(dir);
        }
    }
    Ok(())
}

async fn reconcile(
    db: &mut Connection,
    scope: &db::CacheScope,
    owner: &str,
    source: &Value,
    dir: &Path,
    stopped: &watch::Receiver<bool>,
) -> Result<bool> {
    let trigger = move_to_global::Trigger::Checkout(scope, stopped);
    let id = source["id"].as_str().ok_or("Missing project")?;
    let project = crate::governance::project(db, id)?;
    if db::get(db, "user")? != owner {
        return Ok(false);
    }
    let current = sources::select(&project, source["sourceId"].as_str())?;
    if directory(&current).as_deref() != Some(dir) {
        return Ok(false);
    }
    let mut moved = false;
    let mut retry = false;
    for resource in db::rows(
        db,
        "SELECT value FROM resources WHERE project=?1 AND id IN (
            SELECT id FROM bindings WHERE project=?1 AND json_valid(value)
            AND json_extract(value,'$.globalSkillInstalled')=1
            AND coalesce(json_extract(value,'$.globalSkillReadOnly'),0)=0
            AND json_extract(value,'$.globalSkillSourceId') IS ?2
         ) AND json_extract(value,'$.sourceId') IS ?2",
        &[&id, &source["sourceId"].as_str()],
    )? {
        if *stopped.borrow() || SyncQueue::held(db, id, SyncQueue::now())? {
            break;
        }
        if let Some(skill) = move_to_global::pending(&project, &resource) {
            crate::host::get().check_checkout()?;
            match move_to_global::reconcile(db, owner, &project, &skill, trigger).await? {
                move_to_global::Outcome::Moved(_) => moved = true,
                move_to_global::Outcome::Busy => {
                    retry = true;
                    break;
                }
                move_to_global::Outcome::Skipped => {}
            }
        }
    }
    if moved && !*stopped.borrow() && &db::CacheScope::current()? == scope {
        // A slow reader should never hold the workspace. Its durable request
        // stays queued for normal sync if this immediate refresh fails.
        crate::codex_skills::retry_project(db, id)?;
    }
    Ok(retry)
}
