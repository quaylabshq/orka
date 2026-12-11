use crate::db::{self, Result};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::borrow::Cow;
use uuid::Uuid;

const SERVICE: &str = "intakeService";
const MAX_ACKS: usize = 200;
const RETENTION_SECONDS: i64 = 90 * 24 * 60 * 60;

/// Remember support only for the service that supplied the capability.
pub(crate) fn remember_service(db: &Connection, origin: &str, enabled: bool) -> Result<()> {
    let service = json!({"origin": origin.trim_end_matches('/'), "enabled": enabled});
    if db::get(db, SERVICE)? != service {
        db::set(db, SERVICE, &service)?;
    }
    Ok(())
}

pub(crate) fn supported(db: &Connection, origin: &str) -> Result<bool> {
    let service = db::get(db, SERVICE)?;
    Ok(service["origin"] == origin.trim_end_matches('/') && service["enabled"] == true)
}

/// Keep the route stored in the outbox unchanged. Negotiate on dispatch.
pub(crate) fn path(path: &str, enabled: bool) -> Cow<'_, str> {
    if enabled {
        let separator = if path.contains('?') { '&' } else { '?' };
        format!("{path}{separator}intake=1").into()
    } else {
        path.into()
    }
}

fn uuid(value: &Value) -> Option<String> {
    Uuid::parse_str(value.as_str()?)
        .ok()
        .map(|id| id.to_string())
}

fn outcome(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|value| matches!(*value, "kept" | "merged" | "held" | "dropped" | "rejected"))
}

/// The only successful push reply without a resource event. The service
/// verified that this upload left the existing revision and its metadata intact.
pub(crate) fn unchanged(reply: &Value) -> bool {
    reply["event"].is_null()
        && reply["conflict"] == false
        && reply["outcome"] == "dropped"
        && reply["reason"] == "unchanged"
        && uuid(&reply["id"]).is_some()
}

/// Remember just the intake summary when the upload succeeds. A full heartbeat
/// decision, even one recorded while the upload was still finishing, takes precedence.
pub(crate) fn record_summary(db: &Connection, change: &Value, reply: &Value) -> Result<()> {
    let (Some(id), Some(project), Some(request), Some(resource), Some(outcome)) = (
        uuid(&reply["id"]),
        uuid(&change["projectId"]),
        uuid(&change["id"]),
        uuid(&change["resource"]["resourceId"]),
        outcome(&reply["outcome"]),
    ) else {
        return Ok(());
    };
    let value = json!({
        "id": id,
        "projectId": project,
        "requestId": request,
        "resourceId": resource,
        "audience": "team",
        "kind": change["resource"]["kind"],
        "outcome": outcome,
        "reason": reply["reason"],
    });
    db.execute(
        "INSERT INTO intake_receipts(id,project,request,value,seen_at) VALUES(?1,?2,?3,?4,?5)
         ON CONFLICT(id) DO NOTHING",
        params![
            id,
            project,
            request,
            value.to_string(),
            chrono::Utc::now().timestamp()
        ],
    )
    .map(drop)
    .map_err(|error| error.to_string())
}

/// The next oldest bounded batch of durable acknowledgements. A server that
/// never answers leaves them pending for the next heartbeat or app launch.
pub(crate) fn pending(db: &Connection) -> Result<Vec<String>> {
    let mut statement = db
        .prepare_cached(
            "SELECT ack_token FROM intake_receipts WHERE ack_token IS NOT NULL
             ORDER BY seen_at,id LIMIT ?1",
        )
        .map_err(|error| error.to_string())?;
    let rows = statement
        .query_map([MAX_ACKS as i64], |row| row.get(0))
        .map_err(|error| error.to_string())?;
    rows.collect::<rusqlite::Result<_>>()
        .map_err(|error| error.to_string())
}

/// Run in the heartbeat answer transaction. Clear only the successfully sent
/// tokens, then record any newer decision and its token together. An old token
/// cannot acknowledge a changed outcome.
pub(crate) fn answered(db: &Connection, sent: &Value, answer: &Value) -> Result<()> {
    let Some(receipts) = answer["receipts"].as_array() else {
        return Ok(());
    };
    if let Some(tokens) = sent["receiptAcks"].as_array() {
        let mut clear = db
            .prepare_cached("UPDATE intake_receipts SET ack_token=NULL WHERE ack_token=?1")
            .map_err(|error| error.to_string())?;
        for token in tokens.iter().filter_map(Value::as_str) {
            clear.execute([token]).map_err(|error| error.to_string())?;
        }
    }
    let now = chrono::Utc::now().timestamp();
    for receipt in receipts.iter().take(MAX_ACKS) {
        record_decision(db, receipt, now)?;
    }
    db.execute(
        "DELETE FROM intake_receipts WHERE seen_at < ?1",
        [now - RETENTION_SECONDS],
    )
    .map(drop)
    .map_err(|error| error.to_string())
}

fn record_decision(db: &Connection, receipt: &Value, now: i64) -> Result<()> {
    let (Some(id), Some(project), Some(request), Some(token), Some(decided_at)) = (
        uuid(&receipt["id"]),
        uuid(&receipt["projectId"]),
        uuid(&receipt["requestId"]),
        uuid(&receipt["ackToken"]),
        receipt["decidedAt"]
            .as_str()
            .and_then(|value| chrono::DateTime::parse_from_rfc3339(value).ok()),
    ) else {
        return Ok(());
    };
    if receipt["audience"] != "team"
        || uuid(&receipt["resourceId"]).is_none()
        || outcome(&receipt["outcome"]).is_none()
    {
        return Ok(());
    }
    let mut value = receipt.clone();
    if let Some(fields) = value.as_object_mut() {
        fields.remove("ackToken");
    }
    db.execute(
        "INSERT INTO intake_receipts(id,project,request,value,decided_at,seen_at,ack_token)
         VALUES(?1,?2,?3,?4,?5,?6,?7)
         ON CONFLICT(id) DO UPDATE SET value=excluded.value,decided_at=excluded.decided_at,
            seen_at=excluded.seen_at,ack_token=excluded.ack_token
         WHERE intake_receipts.project=excluded.project AND intake_receipts.request=excluded.request
            AND (intake_receipts.decided_at IS NULL OR intake_receipts.decided_at<=excluded.decided_at)",
        params![id, project, request, value.to_string(), decided_at.timestamp_micros(), now, token],
    )
    .map(drop)
    .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receipt() -> Value {
        json!({
            "id": Uuid::new_v4().to_string(),
            "projectId": Uuid::new_v4().to_string(),
            "requestId": Uuid::new_v4().to_string(),
            "resourceId": Uuid::new_v4().to_string(),
            "audience": "team",
            "kind": "session",
            "outcome": "held",
            "reason": "conflict",
            "decidedAt": "2026-12-11T01:00:00Z",
            "ackToken": Uuid::new_v4().to_string(),
        })
    }

    #[test]
    fn intake_summary_preserves_the_later_complete_decision() {
        let root = tempfile::tempdir().unwrap();
        let db = db::open_at(root.path()).unwrap();
        let decision = receipt();
        let change = json!({
            "id": decision["requestId"],
            "projectId": decision["projectId"],
            "resource": {"resourceId": decision["resourceId"], "kind": "session"},
        });
        let summary = json!({
            "id": decision["id"], "outcome": "dropped", "reason": "unchanged", "conflict": false,
        });
        assert_eq!(path("/v2/sync/push", false), "/v2/sync/push");
        assert_eq!(path("/v2/sync/push", true), "/v2/sync/push?intake=1");
        assert_eq!(
            path("/v2/sync/push?memoryDecision=2", true),
            "/v2/sync/push?memoryDecision=2&intake=1",
        );
        assert!(unchanged(&summary));
        assert!(!unchanged(
            &json!({"outcome":"dropped","reason":"unchanged"})
        ));
        record_summary(&db, &change, &summary).unwrap();
        assert!(pending(&db).unwrap().is_empty());

        answered(&db, &Value::Null, &json!({"receipts": [decision]})).unwrap();
        record_summary(&db, &change, &summary).unwrap();
        let stored: String = db
            .query_row("SELECT value FROM intake_receipts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&stored).unwrap()["outcome"],
            "held"
        );
    }

    #[test]
    fn intake_receipts_isolate_scopes_and_guard_newer_decisions() {
        let root = tempfile::tempdir().unwrap();
        let db = db::open_at(&root.path().join("account-a")).unwrap();
        let other = db::open_at(&root.path().join("account-b")).unwrap();
        remember_service(&db, "https://service.example/", true).unwrap();
        assert!(supported(&db, "https://service.example").unwrap());
        assert!(!supported(&db, "https://other.example").unwrap());
        assert!(!supported(&other, "https://service.example").unwrap());
        let original = receipt();
        let mut latest = original.clone();
        latest["ackToken"] = json!(Uuid::new_v4().to_string());
        latest["decidedAt"] = json!("2026-12-11T01:00:00.000001Z");
        latest["outcome"] = json!("kept");
        latest["reason"] = Value::Null;
        let mut other_project = latest.clone();
        other_project["projectId"] = json!(Uuid::new_v4().to_string());
        other_project["ackToken"] = json!(Uuid::new_v4().to_string());
        other_project["decidedAt"] = json!("2026-12-11T01:00:01Z");
        let mut same_request = other_project.clone();
        same_request["id"] = json!(Uuid::new_v4().to_string());
        answered(&db, &Value::Null, &json!({"receipts": [original]})).unwrap();
        answered(
            &db,
            &json!({"receiptAcks": [original["ackToken"]]}),
            &json!({"receipts": [latest, original, other_project, same_request]}),
        )
        .unwrap();
        let tokens = pending(&db).unwrap();
        assert_eq!(tokens.len(), 2);
        assert!(tokens.contains(&latest["ackToken"].as_str().unwrap().to_owned()));
        assert!(tokens.contains(&same_request["ackToken"].as_str().unwrap().to_owned()));
        assert!(pending(&other).unwrap().is_empty());
    }

    #[test]
    fn intake_receipts_take_only_one_protocol_batch_of_acks() {
        let root = tempfile::tempdir().unwrap();
        let db = db::open_at(root.path()).unwrap();
        let first: Vec<Value> = (0..MAX_ACKS).map(|_| receipt()).collect();
        let extra = receipt();
        answered(&db, &Value::Null, &json!({"receipts": first})).unwrap();
        answered(&db, &Value::Null, &json!({"receipts": [extra]})).unwrap();
        let batch = pending(&db).unwrap();
        assert_eq!(batch.len(), MAX_ACKS);
        answered(
            &db,
            &json!({"receiptAcks": batch}),
            &json!({"receipts": []}),
        )
        .unwrap();
        assert_eq!(pending(&db).unwrap().len(), 1);
    }
}
