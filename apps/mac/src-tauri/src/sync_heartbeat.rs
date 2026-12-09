//! The sync heartbeat. While Orka runs, it tells a service that advertises
//! `syncHeartbeat: 1`, about once a minute, which projects this Mac syncs and
//! how far each has pulled. The bodies are `syncHeartbeatRequest` and
//! `syncHeartbeatResponse` in orka-api's `packages/protocol/src/sync.ts`.

use crate::{
    db::{self, Result},
    sync::{api_at, SyncError},
};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const PATH: &str = "/v2/sync/heartbeat";
/// The spacing before the service names one, and after a heartbeat fails.
const SPACING: Duration = Duration::from_secs(60);
/// How long to believe a service that takes no heartbeats before asking again.
const RECHECK: Duration = Duration::from_secs(10 * 60);
/// The most projects a heartbeat lists.
const MAX_PROJECTS: usize = 1000;

/// The heartbeat of one background worker.
pub(crate) struct Heartbeat {
    due: Instant,
    /// The service last asked, whether it takes heartbeats, and, if it
    /// doesn't, when to ask again.
    service: Option<(String, bool, Instant)>,
}

impl Heartbeat {
    pub(crate) fn new() -> Self {
        Self {
            due: Instant::now(),
            service: None,
        }
    }

    /// Sends a heartbeat when one is due. One that fails waits for the next.
    pub(crate) async fn beat(&mut self) {
        if Instant::now() < self.due {
            return;
        }
        let spacing = self.send().await.ok().flatten().unwrap_or(SPACING);
        self.due = Instant::now() + spacing;
    }

    /// Sends one heartbeat for the selected account and returns the spacing
    /// the service asked for, or nothing when it took no heartbeat.
    async fn send(&mut self) -> Result<Option<Duration>> {
        let scope = db::CacheScope::current()?;
        let (Some(owner), origin) = (scope.account(), scope.origin()) else {
            return Ok(None);
        };
        let device = db::get(&scope.open()?, "device")?;
        let Some(device) = device.as_str().filter(|_| !origin.is_empty()) else {
            return Ok(None);
        };
        if !self.accepts(owner, origin).await? {
            return Ok(None);
        }
        let body = json!({
            "deviceId": device,
            "appVersion": env!("CARGO_PKG_VERSION"),
            "projects": listed(&scope.open()?)?,
        });
        let answer = api_at(owner, origin, "POST", PATH, Some(&body))
            .await
            .inspect_err(|error| {
                // A service rolled back to one without heartbeats answers 404.
                if SyncError(error).status() == Some(404) {
                    self.service = None;
                }
            })?;
        Ok(Some(spacing(&answer)))
    }

    /// Whether `origin` takes heartbeats. A service that does is believed
    /// until a heartbeat gets 404.
    async fn accepts(&mut self, owner: &str, origin: &str) -> Result<bool> {
        if let Some((service, takes, until)) = &self.service {
            if service == origin && (*takes || Instant::now() < *until) {
                return Ok(*takes);
            }
        }
        let instance = api_at(owner, origin, "GET", "/v2/instance", None).await?;
        let takes = instance["syncHeartbeat"] == 1;
        self.service = Some((origin.to_owned(), takes, Instant::now() + RECHECK));
        Ok(takes)
    }
}

/// Each project this Mac syncs, with its pull cursor and, once known, its
/// policy revision.
fn listed(db: &Connection) -> Result<Vec<Value>> {
    let mut query = db
        .prepare(&format!(
            "SELECT id,(SELECT cursor FROM cursors WHERE project=projects.id),
                    (SELECT value FROM meta WHERE key='policyRevision:'||projects.id)
             FROM projects WHERE {} ORDER BY id",
            crate::projects::ACTIVE
        ))
        .map_err(|e| e.to_string())?;
    let rows = query
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<i64>>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        })
        .and_then(|rows| rows.collect::<rusqlite::Result<Vec<_>>>())
        .map_err(|e| e.to_string())?;
    let mut projects = Vec::new();
    // The service takes only hyphenated project IDs.
    for (id, cursor, policy) in rows
        .into_iter()
        .filter(|(id, _, _)| id.len() == 36 && uuid::Uuid::parse_str(id).is_ok())
        .take(MAX_PROJECTS)
    {
        let mut project = json!({"projectId": id, "cursor": cursor.unwrap_or(0).max(0)});
        let revision = policy
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
            .and_then(|revision| revision.as_i64())
            .filter(|revision| *revision >= 0);
        if let Some(revision) = revision {
            project["policyRevision"] = json!(revision);
        }
        projects.push(project);
    }
    Ok(projects)
}

/// The spacing the service asks for, held between 10 seconds and an hour.
fn spacing(answer: &Value) -> Duration {
    answer["nextHeartbeatSeconds"]
        .as_u64()
        .map_or(SPACING, |seconds| {
            Duration::from_secs(seconds.clamp(10, 3600))
        })
}

#[cfg(all(test, unix))]
#[path = "sync_heartbeat_tests.rs"]
mod tests;
