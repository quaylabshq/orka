//! Frozen learned-memory requests. The draft ID is content-addressed (A → B → A
//! reuses it); the request ID identifies one particular submission.
use crate::{
    context_sharing::QUEUE_PATH,
    db::{self, Result},
    governance,
};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::{json, Value};
use std::sync::LazyLock;
use uuid::Uuid;

// An older executable cannot clear our dispatch marker. After a restart, an
// unacknowledged legacy-compatible request is conservatively treated as sent.
use crate::memory_upload_review::{CONTEXT_LIMIT, LOCAL_REVIEW};
static PROCESS: LazyLock<String> = LazyLock::new(|| Uuid::new_v4().to_string());

pub fn learned(resource: &Value) -> bool {
    resource["kind"] == "memory" && !governance::protected(resource)
}

/// The governance API represents a private hold as a closed request so older
/// clients can drain it. Accept that marker only for the author's frozen upload.
pub fn retained_request(change: &Value, request: &Value, owner: Option<&str>) -> Result<bool> {
    if request["retained"] != true {
        return Ok(false);
    }
    if owner.is_some()
        && request["author"].as_str() == owner
        && request["type"] == "change"
        && request["decisionKind"] == "memory_conflict"
        && request["status"] == "rejected"
        && learned(&change["resource"])
        && change["id"].is_string()
        && change["id"] == request["id"]
        && change["projectId"].is_string()
        && change["projectId"] == request["projectId"]
        && change["resource"]["resourceId"].is_string()
        && change["resource"]["resourceId"] == request["resourceId"]
    {
        return Ok(true);
    }
    Err("Retained memory differs from the frozen submission".into())
}

pub fn applies(queued: &Value) -> bool {
    queued["path"] == QUEUE_PATH && learned(&queued["value"]["resource"])
}

pub fn mark_unsent(draft: &mut Value) {
    if learned(&draft["resource"]) {
        draft["unsentMemory"] = json!({"requestId":draft["requestId"],"process":*PROCESS});
    }
}

fn unsent(draft: &Value, id: &str) -> bool {
    draft["unsentMemory"]["requestId"] == id && draft["unsentMemory"]["process"] == PROCESS.as_str()
}

pub fn current(db: &Connection, queued: &Value) -> Result<bool> {
    if !applies(queued) {
        return Ok(true);
    }
    let is_current: Option<bool> = db.query_row(
        "SELECT d.id IS NOT NULL AND json_extract(o.value,'$.id')=o.id
             AND json_extract(d.value,'$.requestId') IS o.id AND json_extract(d.value,'$.submission.id') IS o.id
             AND NOT (json_extract(d.value,'$.status')='dismissed' AND json_extract(d.value,'$.dismissalReason') IS 'source_replaced')
         FROM outbox o LEFT JOIN drafts d ON d.project=o.project AND d.id=json_extract(o.value,'$.contextDraft')
         WHERE o.project=?1 AND o.id=?2 AND o.path=?3 AND json_extract(o.value,'$.contextDraft')=?4",
        params![queued["project"].as_str(),queued["id"].as_str(),QUEUE_PATH,queued["value"]["contextDraft"].as_str()],
        |row| row.get(0),
    ).optional().map_err(|e|e.to_string())?;
    match is_current {
        None => Ok(false), // Already retired by capture or upgrade reconciliation.
        Some(true) => Ok(true),
        Some(false) => Err(
            "409: Frozen memory submission differs from its draft; review the saved edit.".into(),
        ),
    }
}

/// The commit of this transaction is the point of dispatch. Replacement either
/// wins first, or retains this immutable request as possibly delivered.
pub fn begin_dispatch(db: &Connection, queued: &Value) -> Result<bool> {
    if !applies(queued) {
        return Ok(true);
    }
    let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    if !current(&tx, queued)? {
        return Ok(false);
    }
    tx.execute(
        "UPDATE drafts SET value=json_remove(value,'$.unsentMemory') WHERE id=? AND project=?",
        params![
            queued["value"]["contextDraft"].as_str(),
            queued["project"].as_str()
        ],
    )
    .map_err(|e| e.to_string())?;
    // A previous rejection does not establish the outcome of this attempt.
    tx.execute(
        "UPDATE outbox SET error=NULL WHERE id=?",
        [queued["id"].as_str()],
    )
    .map_err(|e| e.to_string())?;
    tx.commit().map_err(|e| e.to_string())?;
    Ok(true)
}

pub fn reconcile(db: &Connection, project: &str) -> Result<()> {
    if db.is_autocommit() {
        let tx = Transaction::new_unchecked(db, TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        reconcile(&tx, project)?;
        return tx.commit().map_err(|e| e.to_string());
    }
    let candidates = db::rows(db,
        "SELECT json_object('id',o.id,'value',json(o.value),'error',o.error,'draft',json(d.value))
         FROM outbox o JOIN drafts d ON d.id=json_extract(o.value,'$.contextDraft') AND d.project=o.project
         WHERE o.project=? AND o.path=? AND o.id=json_extract(o.value,'$.id')
           AND json_extract(o.value,'$.resource.kind')='memory'
           AND (json_extract(d.value,'$.dismissalReason')='source_replaced'
                OR json_extract(d.value,'$.requestId') IS NOT o.id)",
        &[&project,&QUEUE_PATH])?;
    for row in candidates {
        let frozen = &row["value"];
        if !learned(&frozen["resource"]) {
            continue;
        }
        let id = row["id"].as_str().ok_or("Missing request ID")?;
        let draft = &row["draft"];
        if draft["status"] == "local" && draft["requestId"] == id {
            continue;
        }
        let rejected = matches!(row["error"].as_str(), Some(CONTEXT_LIMIT | LOCAL_REVIEW));
        let state = if draft["retiredMemoryUploads"][id]["status"] == "pending"
            || row["error"] == crate::selective_sharing::OWNER_DECISION_PENDING
        {
            "pending"
        } else if rejected || unsent(draft, id) {
            "retired"
        } else {
            "unknown"
        };
        let draft_id = frozen["contextDraft"]
            .as_str()
            .ok_or("Missing context draft")?;
        let path = format!("$.retiredMemoryUploads.\"{id}\"");
        db.execute(
            "UPDATE drafts SET value=json_set(value,?,json(?)) WHERE project=? AND id=?",
            params![
                path,
                json!({"change":frozen,"status":state}).to_string(),
                project,
                draft_id
            ],
        )
        .map_err(|e| e.to_string())?;
        if state == "unknown" {
            // Older desktops also honor these two fields. If the user rolls back
            // before another pull, an already-waiting successor stays private.
            db.execute("UPDATE drafts SET value=json_set(value,'$.automaticSharing',json('false'),'$.conflictReview',json('true'),'$.memoryUploadReview',json('true'))
                WHERE project=? AND json_extract(value,'$.resource.resourceId')=?
                  AND json_extract(value,'$.status')='local' AND json_extract(value,'$.automaticSharing')=1
                  AND json_extract(value,'$.submission') IS NULL",
                params![project,draft["resource"]["resourceId"].as_str()]).map_err(|e|e.to_string())?;
        }
        db.execute("DELETE FROM outbox WHERE project=? AND path=? AND id=? AND json_extract(value,'$.contextDraft')=?",
            params![project,QUEUE_PATH,id,frozen["contextDraft"].as_str()]).map_err(|e|e.to_string())?;
    }
    // Old manual suggestions recorded the frozen submission, then posted it
    // inline without an outbox row. A crash after sending leaves this shape.
    let inline = db::rows(db,
       "SELECT value FROM drafts d WHERE project=? AND json_extract(value,'$.status')='dismissed'
        AND json_extract(value,'$.dismissalReason')='source_replaced' AND json_extract(value,'$.resource.kind')='memory'
        AND json_extract(value,'$.requestId')=json_extract(value,'$.submission.id') AND json_extract(value,'$.submission.projectId')=project
        AND NOT EXISTS (SELECT 1 FROM outbox o WHERE o.project=d.project AND o.id=json_extract(d.value,'$.requestId'))
        AND NOT EXISTS (SELECT 1 FROM json_each(d.value,'$.retiredMemoryUploads') h WHERE h.key=json_extract(d.value,'$.requestId'))",
        &[&project])?;
    for mut draft in inline {
        if !learned(&draft["resource"]) {
            continue;
        }
        let id = draft["requestId"]
            .as_str()
            .ok_or("Missing request ID")?
            .to_owned();
        let target = draft["submission"]["resource"]["resourceId"]
            .as_str()
            .ok_or("Missing memory target")?
            .to_owned();
        draft["retiredMemoryUploads"][&id] =
            json!({"change":draft["submission"],"status":"unknown"});
        db::upsert(
            db,
            "drafts",
            draft["id"].as_str().ok_or("Missing draft")?,
            project,
            &draft,
        )?;
        hold_legacy_successors(db, project, &target)?;
    }
    Ok(())
}

/// Older desktops could have already frozen the successor of a manual submission
/// with a lost response. Preserve both IDs for reconciliation before sharing again.
fn hold_legacy_successors(db: &Connection, project: &str, target: &str) -> Result<()> {
    let rows = db::rows(db,
        "SELECT json_object('draft',json(d.value),'queued',json(o.value),'error',o.error)
         FROM drafts d LEFT JOIN outbox o ON o.id=json_extract(d.value,'$.requestId') AND o.project=d.project
           AND o.path=? AND json_extract(o.value,'$.contextDraft')=d.id AND json_extract(o.value,'$.id')=o.id
         WHERE d.project=? AND json_extract(d.value,'$.status')='local'
           AND json_extract(d.value,'$.requestId')=json_extract(d.value,'$.submission.id')
           AND json_extract(d.value,'$.submission.projectId')=d.project
           AND json_extract(d.value,'$.submission.resource.resourceId')=?",
        &[&QUEUE_PATH, &project, &target])?;
    for row in rows {
        let mut draft = row["draft"].clone();
        if !learned(&draft["resource"]) {
            continue;
        }
        let automatic =
            draft["automaticSharing"] == true && row["queued"]["reviewRequired"] != true;
        let id = draft["requestId"]
            .as_str()
            .ok_or("Missing request ID")?
            .to_owned();
        let change = if row["queued"].is_object() {
            &row["queued"]
        } else {
            &draft["submission"]
        };
        let status = if unsent(&draft, &id) || row["error"] == CONTEXT_LIMIT {
            "retired"
        } else {
            "unknown"
        };
        draft["retiredMemoryUploads"][&id] = json!({"change":change,"status":status});
        draft["automaticSharing"] = json!(false);
        draft["conflictReview"] = json!(true);
        draft["memoryUploadReview"] = json!(automatic);
        for field in ["submission", "requestId", "request", "unsentMemory"] {
            draft
                .as_object_mut()
                .ok_or("Invalid memory draft")?
                .remove(field);
        }
        let draft_id = draft["id"].as_str().ok_or("Missing draft")?;
        db::upsert(db, "drafts", draft_id, project, &draft)?;
        db.execute("DELETE FROM outbox WHERE project=? AND path=? AND id=? AND json_extract(value,'$.contextDraft')=?",
            params![project,QUEUE_PATH,id,draft_id]).map_err(|e|e.to_string())?;
    }
    Ok(())
}

/// A suggestion already submitted to the server still requires a decision.
/// Keep its request identity for the feed, and stop treating it as an active
/// local draft eligible for automatic self-approval.
pub fn replace_proposed(
    db: &Connection,
    project: &str,
    resource: &Value,
    successor: &str,
) -> Result<()> {
    for mut draft in db::rows(db,
        "SELECT value FROM drafts WHERE project=? AND id<>? AND json_extract(value,'$.status')='proposed'
           AND json_extract(value,'$.resource.resourceId')=? AND json_extract(value,'$.submission.id')=json_extract(value,'$.requestId')",
        &[&project,&successor,&resource["resourceId"].as_str()])? {
        let id=draft["requestId"].as_str().ok_or("Missing request ID")?.to_owned();
        draft["retiredMemoryUploads"][&id] = json!({"change":draft["submission"],"status":"pending"});
        draft["status"]=json!("dismissed");
        draft["dismissalReason"]=json!("source_replaced");
        db::upsert(db,"drafts",draft["id"].as_str().ok_or("Missing context draft")?,project,&draft)?;
    }
    Ok(())
}

pub fn unsettled(db: &Connection, project: &str, resource: &Value) -> Result<Vec<Value>> {
    db::rows(
        db,
        "SELECT json_object('draft',d.id,'id',h.key,'status',json_extract(h.value,'$.status'))
         FROM drafts d, json_each(d.value,'$.retiredMemoryUploads') h
         WHERE d.project=? AND json_extract(h.value,'$.change.resource.resourceId')=?
           AND json_extract(h.value,'$.status') IN ('unknown','checked','pending')",
        &[&project, &resource["resourceId"].as_str()],
    )
}

/// Called at the end of a successful pull. A visible approval is stronger
/// evidence than an absent one. An absent request alone cannot prove a write
/// failed, so preserve that case for review against the refreshed revision.
pub fn refresh(draft: &mut Value, requests: &[Value], pulled: bool, owner: Option<&str>) -> bool {
    let Some(history) = draft
        .get_mut("retiredMemoryUploads")
        .and_then(Value::as_object_mut)
    else {
        return false;
    };
    let mut changed = false;
    for (id, entry) in history {
        if !matches!(
            entry["status"].as_str(),
            Some("unknown" | "checked" | "pending")
        ) {
            continue;
        }
        let status = if let Some(request) = requests.iter().find(|r| {
            r["id"] == id.as_str()
                && r["resourceId"] == entry["change"]["resource"]["resourceId"]
                && r["projectId"] == entry["change"]["projectId"]
        }) {
            let Ok(retained) = retained_request(&entry["change"], request, owner) else {
                continue;
            };
            if retained {
                Some("held")
            } else if request["decisionKind"] == "memory_conflict" && request["status"] == "stale" {
                Some("pending")
            } else {
                request["status"]
                    .as_str()
                    .filter(|s| matches!(*s, "pending" | "approved" | "rejected" | "stale"))
            }
        } else if pulled && entry["status"] == "unknown" {
            Some("checked")
        } else {
            None
        };
        if let Some(status) = status {
            if entry["status"] != status {
                entry["status"] = json!(status);
                changed = true;
            }
        }
    }
    changed
}

pub fn allow_reviewed(
    db: &Connection,
    project: &str,
    draft: &Value,
    input: &Value,
) -> Result<bool> {
    if !learned(&draft["resource"]) {
        return Ok(false);
    }
    let resource = crate::context_sharing::publication_resource(db, project, &draft["resource"])?;
    let holds = unsettled(db, project, &resource)?;
    if holds.is_empty() {
        return Ok(false);
    }
    if holds.iter().any(|h| h["status"] == "pending") {
        return Err("An earlier memory suggestion is awaiting a decision.".into());
    }
    if holds.iter().any(|h| h["status"] != "checked")
        || !input["reviewedRevision"].is_u64()
        || input["reviewedFiles"] != draft["resource"]["files"]
        || !input["reviewedFiles"].is_array()
        || draft["status"] != "local"
        || governance::latest_draft(
            db,
            project,
            draft["resource"]["resourceId"]
                .as_str()
                .ok_or("Missing resource")?,
        )?
        .is_none_or(|latest| latest["id"] != draft["id"])
    {
        return Err(
            "Sync and review the current shared memory before submitting this replacement.".into(),
        );
    }
    crate::projects::require_sharing(db, project, "memory")?;
    for hold in holds {
        db.execute(
            "UPDATE drafts SET value=json_set(value,?, 'reviewed') WHERE project=? AND id=?",
            params![
                format!(
                    "$.retiredMemoryUploads.\"{}\".status",
                    hold["id"].as_str().ok_or("Missing request ID")?
                ),
                project,
                hold["draft"].as_str()
            ],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(true)
}

/// A definitive HTTP failure can arrive after capture already archived the request.
pub fn settle_failure(db: &Connection, queued: &Value, error: &str) -> Result<()> {
    if !applies(queued) || error != CONTEXT_LIMIT {
        return Ok(());
    }
    let id = queued["id"].as_str().ok_or("Missing request ID")?;
    let status = format!("$.retiredMemoryUploads.\"{id}\".status");
    db.execute("UPDATE drafts SET value=json_set(value,?1,'retired') WHERE id=?2 AND project=?3 AND json_extract(value,?1) IN ('unknown','checked')",
        params![status,queued["value"]["contextDraft"].as_str(),queued["project"].as_str()]).map_err(|e|e.to_string())?;
    Ok(())
}
