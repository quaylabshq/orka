//! Only a freshly authorized, already installed revision can replace the
//! tracked project package. Neither the paths nor the manifest come from UI.
use super::{context, has_pending_work, reading_resource, report_progress, scope_identity, source};
use crate::{
    db::{self, Result},
    governance,
    host::Progress,
    indexer, projects, shared_skills, sources, sync,
    sync_queue::SyncQueue,
};
use orka_sync::skill_move;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::path::PathBuf;
use uuid::Uuid;

const STALE: &str = "The skill or its repository changed. Review the move again.";
const SYNC_FIRST: &str = "Sync this skill and review any changes before moving it to global.";

struct Installed {
    source: Value,
    resource: Value,
    root: PathBuf,
    global: PathBuf,
    name: String,
    guard: String,
}

fn installed(db: &Connection, project: &Value, input: &Value) -> Result<Installed> {
    let id = input["resourceId"].as_str().ok_or("Choose a skill")?;
    let mut resource = governance::resource(db, id)?;
    // A write receipt may precede the next pull carrying per-item access.
    // The catalog lets us preflight this publication. The service must
    // still confirm write access to the exact item before any removal.
    if resource["access"].is_null() {
        let project_id = project["id"].as_str().ok_or("Missing project")?;
        let catalog = db::get(db, &format!("governance:{project_id}"))?;
        resource["access"] = catalog["access"]["skill"].clone();
    }
    if resource["resourceId"] != id || !shared_skills::move_candidate(project, &resource) {
        return Err("You need write access to move a shared skill to global.".into());
    }
    let source = source(project, &resource)?;
    if !source["mergedIntoSourceId"].is_null()
        || source["firstSyncWaiting"] == true
        || sources::waiting_to_sync(db, &source)?
    {
        return Err(SYNC_FIRST.into());
    }
    let root = PathBuf::from(
        source["path"]
            .as_str()
            .ok_or("Connect this repository first.")?,
    );
    let binding = indexer::binding(db, id)?;
    let base = &binding["base"];
    if resource["localChanges"] == true
        || reading_resource(db, project, input)?["localChanges"] == true
        || has_pending_work(db, project, id, &binding)?
        || binding["installationState"] != "current"
        || !binding["pendingSkillScripts"].is_null()
        || binding["globalSkillReadOnly"] == true
        || !same_revision(base, &resource)
        || !shared_skills::current(&binding, &resource)
    {
        return Err(SYNC_FIRST.into());
    }
    let global = shared_skills::selected(&binding, &resource)?.ok_or(SYNC_FIRST)?;
    if shared_skills::used_elsewhere(db, id, &global)? {
        return Err(orka_sync::skill_move::MULTIPLE_SOURCES.into());
    }
    if binding["paths"] != json!([global]) {
        return Err(SYNC_FIRST.into());
    }
    let name = resource["logicalPath"]
        .as_str()
        .ok_or("Missing skill name")?
        .to_owned();
    let mut folders = shared_skills::project_paths(&root, &resource)?;
    folders.push(global.clone());
    let local_id = sources::resource_id(&source, "skill", &name)?;
    if crate::private_cloud::kept_only_me(db, id, &folders)?
        || (id != local_id && crate::private_cloud::kept_only_me(db, &local_id, &folders)?)
    {
        return Err("This skill is kept in Only me. Its files were preserved.".into());
    }
    let guard = db::digest(
        json!([
            scope_identity(&source),
            indexer::folder_identity(&root)?,
            indexer::folder_identity(&global)?,
            resource,
            binding,
        ])
        .to_string()
        .as_bytes(),
    );
    Ok(Installed {
        source,
        resource,
        root,
        global,
        name,
        guard,
    })
}

fn same_revision(other: &Value, resource: &Value) -> bool {
    other["deleted"] == false
        && [
            "projectId",
            "sourceId",
            "resourceId",
            "kind",
            "source",
            "logicalPath",
            "revision",
            "files",
        ]
        .iter()
        .all(|key| other[key] == resource[key])
}

fn key(input: &Value) -> Result<String> {
    let id = input["resourceId"].as_str().ok_or("Choose a skill")?;
    Ok(format!("move-skill:{id}"))
}

pub(super) fn preview(db: &Connection, project: &Value, input: &Value) -> Result<Value> {
    let _skills = shared_skills::lock()?;
    let skill = installed(db, project, input)?;
    let review = skill_move::review(
        &skill.root,
        &skill.global,
        &skill.name,
        &skill.resource["files"],
    )?;
    let token = Uuid::new_v4().to_string();
    db::set(
        db,
        &key(input)?,
        &json!({
            "accountId":input["accountId"], "serviceOrigin":input["serviceOrigin"],
            "projectId":project["id"], "resourceId":input["resourceId"],
            "revision":skill.resource["revision"], "guard":skill.guard, "fingerprint":review.fingerprint,
            "previewToken":token, "expires":chrono::Utc::now().timestamp()+600,
        }),
    )?;
    Ok(json!({
        "title":skill.resource["title"], "kind":"skill", "previewToken":token,
        "paths":review.paths, "globalPath":skill.global,
        "note":"The shared skill is already installed globally. This stages the project files for removal in Git. Review and commit the change to finish the move for your team."
    }))
}

fn saved(db: &Connection, input: &Value) -> Result<Value> {
    let review = db::get(db, &key(input)?)?;
    if !input["previewToken"].is_string()
        || [
            "accountId",
            "serviceOrigin",
            "projectId",
            "resourceId",
            "previewToken",
        ]
        .iter()
        .any(|key| review[key] != input[key])
        || review["expires"].as_i64().unwrap_or_default() <= chrono::Utc::now().timestamp()
    {
        return Err("This preview is no longer valid. Review the move again.".into());
    }
    Ok(review)
}

async fn authorize(input: &Value, revision: &Value) -> Result<Value> {
    let authorization = sync::api_at(
        input["accountId"].as_str().ok_or("Sign in required")?,
        input["serviceOrigin"].as_str().ok_or("Choose a service")?,
        "POST",
        "/v2/governance/action",
        Some(&json!({"action":"installation","input":{
            "projectId":input["projectId"], "resourceId":input["resourceId"],
            "expectedRevision":revision
        }})),
    )
    .await?;
    if authorization["access"]["mode"] != "publish" {
        return Err("You need write access to move a shared skill to global.".into());
    }
    Ok(authorization)
}

pub(super) async fn confirm(input: &Value, progress: Option<&dyn Progress>) -> Result<Value> {
    // Wait for the service without blocking sync. Recheck the scope and
    // preview under both locks after the request finishes.
    let review = {
        let db = db::open()?;
        context(&db, input)?;
        saved(&db, input)?
    };
    let authorization = authorize(input, &review["revision"]).await?;
    report_progress(progress, json!({"label":"Checking the reviewed files"}));
    let _workspace = projects::lock()?;
    let db = db::open()?;
    let project = context(&db, input)?;
    if saved(&db, input)? != review {
        return Err(STALE.into());
    }
    let skills_lock = shared_skills::lock()?;
    let skill = installed(&db, &project, input)?;
    if review["guard"] != skill.guard || !same_revision(&authorization["resource"], &skill.resource)
    {
        return Err(STALE.into());
    }
    let project_id = project["id"].as_str().ok_or("Choose a project")?;
    let fingerprint = review["fingerprint"].as_str().ok_or(STALE)?;
    // Consume before staging so even a restored checkout cannot replay the move.
    db::set(&db, &key(input)?, &Value::Null)?;
    skill_move::apply(
        &skill.root,
        &skill.global,
        &skill.name,
        &skill.resource["files"],
        fingerprint,
    )?;
    drop(skills_lock);
    crate::codex_skills::queue(&db, &skill.source, true)
        .and_then(|()| crate::codex_skills::retry_project(&db, project_id))
        .map_err(|error| {
            format!("Git staged the removals. Sync again to refresh the skill list. {error}")
        })?;
    Ok(json!({"status":"moved"}))
}

/// The feed can be unchanged after an upgrade, so check even installations
/// that did not need a download. Git may have restored a project copy.
pub(crate) fn pending(project: &Value, resource: &Value) -> Option<String> {
    if resource["kind"] != "skill"
        || resource["deleted"] != false
        || resource["local"] == true
        || project["knowledgeRole"] == "consumer"
    {
        return None;
    }
    let source = sources::for_resource(project, resource)?;
    let root = PathBuf::from(source["path"].as_str()?);
    let id = resource["resourceId"].as_str()?;
    skill_move::pending(&root, resource["logicalPath"].as_str()?).then(|| id.to_owned())
}

#[derive(Clone, Copy)]
pub(crate) enum Trigger<'a> {
    Sync,
    Checkout(&'a db::CacheScope, &'a tokio::sync::watch::Receiver<bool>),
}

impl Trigger<'_> {
    // Sync already owns the project. A checkout takes it only for local
    // checks and edits, yielding to foreground work and scheduled retries.
    fn claim(self, db: &Connection, project: &str) -> Result<Option<projects::OperationLock>> {
        if projects::foreground_waiting()? {
            return Err(shared_skills::BUSY.into());
        }
        if SyncQueue::cancelled(db, project)? {
            return Err(SYNC_FIRST.into());
        }
        let Self::Checkout(scope, stopped) = self else {
            return Ok(None);
        };
        let lock = projects::try_lock_scope(Some(project))?.ok_or(shared_skills::BUSY)?;
        // Cancelling an unclaimed job removes its row but leaves a hold.
        if *stopped.borrow()
            || &db::CacheScope::current()? != scope
            || SyncQueue::held(db, project, SyncQueue::now())?
            || SyncQueue::queued(db, project)?
        {
            return Err(SYNC_FIRST.into());
        }
        Ok(Some(lock))
    }
}

pub(crate) enum Outcome {
    Moved(String),
    Busy,
    Skipped,
}

/// Only transient lock contention needs an early retry. Edited or
/// unavailable copies wait for regular sync or explicit review.
pub(crate) async fn reconcile(
    db: &mut Connection,
    owner: &str,
    project: &Value,
    id: &str,
    trigger: Trigger<'_>,
) -> Result<Outcome> {
    match automatic(db, owner, project, id, trigger).await {
        Ok(Some(name)) => Ok(Outcome::Moved(name)),
        Err(error) if error == shared_skills::BUSY => Ok(Outcome::Busy),
        Err(error) if error == skill_move::RECOVERY_NEEDED => {
            sync::record_result(db, id, Err(error))?;
            Ok(Outcome::Skipped)
        }
        _ => Ok(Outcome::Skipped),
    }
}

/// Never hold the shared installation lock across a network call or use an
/// earlier check to authorize later edits.
async fn automatic(
    db: &mut Connection,
    owner: &str,
    project: &Value,
    id: &str,
    trigger: Trigger<'_>,
) -> Result<Option<String>> {
    let project_id = project["id"].as_str().ok_or("Missing project")?;
    let input = json!({
        "accountId": owner, "serviceOrigin": db::get(db, "config")?["apiUrl"],
        "projectId": project_id, "resourceId": id
    });
    let (guard, fingerprint, revision) = {
        let _project = trigger.claim(db, project_id)?;
        let _skills = shared_skills::lock()?;
        let skill = installed(db, project, &input)?;
        let review = skill_move::review(
            &skill.root,
            &skill.global,
            &skill.name,
            &skill.resource["files"],
        )?;
        (
            skill.guard,
            review.fingerprint,
            skill.resource["revision"].clone(),
        )
    };
    let authorization = authorize(&input, &revision).await?;
    let _project = trigger.claim(db, project_id)?;
    let skills_lock = shared_skills::lock()?;
    crate::host::get().check_checkout()?;
    let current = context(&db::open()?, &input)?;
    let skill = installed(db, &current, &input)?;
    if skill.guard != guard || !same_revision(&authorization["resource"], &skill.resource) {
        return Err(STALE.into());
    }
    let moved = skill_move::automatic(
        &skill.root,
        &skill.global,
        &skill.name,
        &skill.resource["files"],
        &fingerprint,
    )?;
    drop(skills_lock);
    if !moved {
        return Ok(None);
    }
    // The checkout changed even if the skill list refresh cannot be queued.
    let _ = crate::codex_skills::queue(db, &skill.source, true);
    Ok(Some(skill.name))
}
