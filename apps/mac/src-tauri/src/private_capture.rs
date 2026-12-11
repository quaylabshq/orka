use super::{
    capabilities, check_account, discover_bulk_items, needs_capability, one_space, remember,
    saved_items, snapshot, SnapshotMode, BULK, ITEMS, SAVING_OFF, SETTINGS,
};
use crate::{agent_sessions, db, sync};
use chrono::Utc;
use serde_json::{json, Value};
use std::{collections::BTreeMap, time::Duration};

const CAPABILITY: &str = "automaticItemCapture";
const CAPTURE_EVERY_MINUTES: i64 = 15;
const KINDS: [&str; 3] = ["session", "skill", "memory"];

pub(crate) struct Worker(tokio::task::JoinHandle<()>);

impl Worker {
    pub(crate) fn start() -> Self {
        Self(tokio::spawn(async {
            let mut tick = tokio::time::interval(Duration::from_secs(60));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                if let Ok(Some((owner, origin))) = account_to_capture() {
                    let _ = save_due(&owner, &origin).await;
                }
            }
        }))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn account_to_capture() -> db::Result<Option<(String, String)>> {
    let db = db::open()?;
    let user = db::get(&db, "user")?;
    let config = db::get(&db, "config")?;
    let Some((owner, origin)) = user.as_str().zip(config["apiUrl"].as_str()) else {
        return Ok(None);
    };
    if crate::onboarding::snapshot(&db)?["active"] == true || crate::onboarding::sync_running()? {
        return Ok(None);
    }
    Ok(Some((owner.to_owned(), origin.to_owned())))
}

fn supported(service: &Value) -> bool {
    one_space(service) && service[CAPABILITY] == 1
}

async fn read_settings(owner: &str, origin: &str) -> db::Result<Value> {
    check_account(owner, origin)?;
    let answer = sync::api_at(owner, origin, "GET", SETTINGS, None).await?;
    check_account(owner, origin)?;
    Ok(answer)
}

pub(crate) async fn settings(
    owner: &str,
    origin: &str,
    input: Option<&Value>,
) -> db::Result<Value> {
    check_account(owner, origin)?;
    if !supported(&capabilities(owner, origin).await?) {
        return Ok(Value::Null);
    }
    let Some(input) = input else {
        return read_settings(owner, origin).await;
    };
    // The separate MCP access control keeps its own command.
    let fields = input
        .as_object()
        .ok_or("Invalid automatic Only me setting")?;
    if fields.is_empty()
        || fields.iter().any(|(name, value)| match name.as_str() {
            "captureItems" => !value.is_boolean(),
            "noticeSeen" => value != true,
            "captureKinds" => value.as_array().is_none_or(|kinds| {
                kinds
                    .iter()
                    .any(|kind| kind.as_str().is_none_or(|kind| !KINDS.contains(&kind)))
            }),
            _ => true,
        })
    {
        return Err("Invalid automatic Only me setting".into());
    }
    check_account(owner, origin)?;
    let answer = sync::api_at(owner, origin, "PUT", SETTINGS, Some(input)).await?;
    check_account(owner, origin)?;
    Ok(answer)
}

fn capture_kind(kind: &str) -> &str {
    match kind {
        "instructions" => "memory",
        kind => kind,
    }
}

fn allowed(settings: &Value, kind: &str) -> bool {
    let kind = capture_kind(kind);
    settings["captureItems"] == true
        && settings["captureNoticeAt"]
            .as_str()
            .is_some_and(|time| !time.is_empty())
        && KINDS.contains(&kind)
        && settings["captureKinds"]
            .as_array()
            .is_some_and(|kinds| kinds.iter().any(|value| value == kind))
}

fn upload_revision(
    recorded: &Value,
    remote: Option<&Value>,
    project: &str,
    hash: &str,
) -> Option<u64> {
    match remote {
        // A manually saved or independently updated item belongs to its author.
        Some(item) => {
            let revision = item["revision"].as_u64()?;
            (item["projectId"] == project
                && recorded["revision"] == revision
                && recorded["hash"] != hash)
                .then_some(revision)
        }
        // A missing item that we previously saved may have been deleted.
        None => recorded.is_null().then_some(0),
    }
}

pub(crate) async fn save_due(owner: &str, origin: &str) -> db::Result<()> {
    let _guard = BULK
        .try_lock()
        .map_err(|_| "An Only me save is already running")?;
    let scope = db::digest(
        json!([owner, origin.trim_end_matches('/')])
            .to_string()
            .as_bytes(),
    );
    let cycle = format!("private-capture-cycle:{scope}");
    let last = db::get(&check_account(owner, origin)?, &cycle)?;
    if last.as_i64().is_some_and(|last| {
        (0..CAPTURE_EVERY_MINUTES * 60).contains(&(Utc::now().timestamp() - last))
    }) {
        return Ok(());
    }
    db::set(
        &check_account(owner, origin)?,
        &cycle,
        &json!(Utc::now().timestamp()),
    )?;
    let service = capabilities(owner, origin).await?;
    if !supported(&service) {
        return Ok(());
    }
    let settings = read_settings(owner, origin).await?;
    if !KINDS.iter().any(|kind| allowed(&settings, kind)) {
        return Ok(());
    }
    let records = saved_items(owner, origin).await?;
    let remote: BTreeMap<_, _> = records
        .iter()
        .filter_map(|item| Some((item["id"].as_str()?, item)))
        .collect();
    let local_owner = owner.to_owned();
    let local_origin = origin.to_owned();
    let (items, _) = tokio::task::spawn_blocking(move || {
        discover_bulk_items(&local_owner, &local_origin, |kind| allowed(&settings, kind))
    })
    .await
    .map_err(|error| error.to_string())??;

    for (project, resource) in items {
        let selection = json!({
            "accountId":owner,"serviceOrigin":origin,"projectId":project,"resourceId":resource,
        });
        let Ok(mut body) =
            tokio::task::spawn_blocking(move || snapshot(&selection, SnapshotMode::Automatic))
                .await
                .map_err(|error| error.to_string())?
        else {
            continue;
        };
        if needs_capability(&body)
            .is_some_and(|provider| !agent_sessions::supported(provider, &service))
        {
            continue;
        }
        let id = body["id"]
            .as_str()
            .ok_or("Missing Only me item ID")?
            .to_owned();
        let key = format!("private-capture:{scope}:{project}:{id}");
        let previous = db::get(&check_account(owner, origin)?, &key)?;
        let hash = db::digest(body.to_string().as_bytes());
        let Some(revision) =
            upload_revision(&previous, remote.get(id.as_str()).copied(), &project, &hash)
        else {
            continue;
        };

        let settings = read_settings(owner, origin).await?;
        if !allowed(&settings, body["kind"].as_str().unwrap_or_default()) {
            continue;
        }
        body["projectId"] = json!(project);
        body["expectedRevision"] = json!(revision);
        match sync::api_at(
            owner,
            origin,
            "POST",
            &format!("{ITEMS}?metadata=1&automatic=1"),
            Some(&body),
        )
        .await
        {
            Ok(result) if result["id"] == id && result["projectId"] == project => {
                let Some(revision) = result["revision"].as_u64() else {
                    continue;
                };
                let db = check_account(owner, origin)?;
                let tx = db
                    .unchecked_transaction()
                    .map_err(|error| error.to_string())?;
                db::set(&tx, &key, &json!({"revision":revision,"hash":hash}))?;
                remember(&tx, owner, origin, &id)?;
                tx.commit().map_err(|error| error.to_string())?;
            }
            Err(error) if error == SAVING_OFF => {
                let db = check_account(owner, origin)?;
                let _ = crate::governance::set_private_saving(&db, &project, false);
            }
            Err(error) if sync::temporary_service_failure(&error) => return Err(error),
            _ => (),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_requires_the_notice_and_honors_account_settings() {
        let mut settings = json!({
            "captureItems":true,"captureKinds":["session","memory"],"captureNoticeAt":null,
        });
        assert!(!allowed(&settings, "session"));
        settings["captureNoticeAt"] = json!("2026-12-10T12:00:00Z");
        assert!(allowed(&settings, "session"));
        assert!(allowed(&settings, "instructions"));
        assert!(!allowed(&settings, "skill"));
        assert!(!allowed(&settings, "plan"));
        settings["captureItems"] = json!(false);
        assert!(!allowed(&settings, "session"));
    }

    #[test]
    fn capture_changes_only_its_own_unchanged_remote_revision() {
        let recorded = json!({"revision":3,"hash":"older"});
        let item = json!({"projectId":"project","revision":3});
        assert_eq!(
            upload_revision(&Value::Null, None, "project", "new"),
            Some(0)
        );
        assert_eq!(
            upload_revision(&recorded, Some(&item), "project", "new"),
            Some(3)
        );
        assert_eq!(
            upload_revision(&recorded, Some(&item), "project", "older"),
            None
        );
        assert_eq!(
            upload_revision(&recorded, Some(&item), "other", "new"),
            None
        );
        assert_eq!(
            upload_revision(&Value::Null, Some(&item), "project", "new"),
            None
        );
        assert_eq!(upload_revision(&recorded, None, "project", "new"), None);
        assert_eq!(
            upload_revision(
                &recorded,
                Some(&json!({"projectId":"project","revision":4})),
                "project",
                "new"
            ),
            None
        );
    }
}
