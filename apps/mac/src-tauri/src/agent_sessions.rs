//! Agents whose sessions Orka shares as snapshots, selected or automatic. The
//! agent keeps the original; Orka never writes or deletes its history.
use crate::db::{self, Result};
use serde_json::{json, Value};

pub(crate) const SOURCES: [&str; 3] = ["pi", "opencode", "antigravity"];

pub(crate) fn snapshot_source(source: impl PartialEq<&'static str>) -> bool {
    SOURCES.iter().any(|known| source == *known)
}

pub(crate) fn name(source: &str) -> &'static str {
    match source {
        "pi" => "Pi",
        "opencode" => "OpenCode",
        "antigravity" => "Antigravity",
        _ => "agent",
    }
}

/// The service capability that accepts and validates this source's snapshots.
pub(crate) fn capability(source: &str) -> Option<&'static str> {
    match source {
        "pi" => Some("piSessions"),
        "opencode" => Some("openCodeSessions"),
        "antigravity" => Some("antigravitySessions"),
        _ => None,
    }
}

/// The error a queued snapshot reports while its service is too old. Sync
/// keeps these rows queued instead of failing the rest of the project.
pub(crate) fn service_upgrade(source: &str) -> Option<String> {
    capability(source).map(|_| {
        format!(
            "Update the Orka service to share {} sessions. The selected snapshot is queued on this Mac.",
            name(source)
        )
    })
}

/// Whether a queued snapshot's error only asks for a newer service.
pub(crate) fn service_upgrade_error(error: &str) -> bool {
    SOURCES
        .iter()
        .any(|source| service_upgrade(source).is_some_and(|upgrade| upgrade == error))
}

pub(crate) fn supported(source: &str, capabilities: &Value) -> bool {
    capability(source).is_none_or(|key| capabilities[key] == 1)
}

/// Whether the service stores this session as it would be sent. A compact
/// OpenCode or Antigravity transcript also needs `assistantSources`: a service
/// without it answers that upload with a server error, which sync would treat
/// as an outage and hold every project for.
pub(crate) fn accepted(resource: &Value, capabilities: &Value) -> bool {
    accepts(
        resource["source"].as_str().unwrap_or(""),
        crate::team_compact_session::compact(resource),
        capabilities,
    )
}

fn accepts(source: &str, compact: bool, capabilities: &Value) -> bool {
    supported(source, capabilities)
        && (!matches!(source, "opencode" | "antigravity")
            || !compact
            || capabilities["assistantSources"] == 1)
}

/// The error a session queued by automatic sharing reports while the service
/// cannot store it. Sync keeps it queued and sends everything else.
pub(crate) fn automatic_service_upgrade(source: &str) -> Option<String> {
    capability(source).map(|_| {
        format!(
            "Update the Orka service to share {} sessions automatically. The session is queued on this Mac.",
            name(source)
        )
    })
}

/// Why a session queued by automatic sharing has to wait for the service,
/// checked before anything is sent. Sync sends a session compact whenever the
/// service compacts team sessions. Pi is shared automatically only that way:
/// its complete tree needs the person's consent for each share.
pub(crate) fn automatic_wait(resource: &Value, capabilities: &Value) -> Option<String> {
    let source = resource["source"].as_str().unwrap_or("");
    let compact =
        capabilities["teamCompactSessions"] == 1 || crate::team_compact_session::compact(resource);
    let waits = !accepts(source, compact, capabilities) || (source == "pi" && !compact);
    waits.then(|| automatic_service_upgrade(source)).flatten()
}

const COMPACT_SERVICE: &str = "compactSessionService";

/// Remember whether the service compacts team sessions. A scan cannot ask the
/// service, and it queues Pi sessions only when they will be sent compact.
pub(crate) fn remember_service(
    db: &rusqlite::Connection,
    origin: &str,
    capabilities: &Value,
) -> Result<()> {
    if !capabilities.is_object() {
        return Ok(());
    }
    let service = json!({"origin":origin,"compact":capabilities["teamCompactSessions"] == 1});
    if db::get(db, COMPACT_SERVICE)? != service {
        db::set(db, COMPACT_SERVICE, &service)?;
    }
    Ok(())
}

/// Whether automatic session sharing includes Pi: only while the configured
/// service was last seen compacting team sessions.
pub(crate) fn pi_shared_automatically(db: &rusqlite::Connection) -> Result<bool> {
    let service = db::get(db, COMPACT_SERVICE)?;
    Ok(service["compact"] == true && service["origin"] == db::get(db, "config")?["apiUrl"])
}

#[test]
fn snapshot_sources_need_their_service_capability() {
    assert!(snapshot_source("pi") && snapshot_source("opencode") && snapshot_source("antigravity"));
    assert!(!snapshot_source("codex") && !snapshot_source("claude"));
    let pi = serde_json::json!({"piSessions": 1});
    assert!(supported("pi", &pi) && supported("codex", &pi));
    assert!(!supported("opencode", &pi) && !supported("antigravity", &pi));
    assert!(supported(
        "antigravity",
        &serde_json::json!({"antigravitySessions": 1})
    ));
    assert!(supported(
        "opencode",
        &serde_json::json!({"openCodeSessions": 1})
    ));
}

#[test]
fn compact_opencode_and_antigravity_sessions_also_need_assistant_sources() {
    use serde_json::json;
    let sources = json!({"piSessions": 1, "openCodeSessions": 1, "antigravitySessions": 1});
    let mut every = sources.clone();
    every["assistantSources"] = json!(1);
    for source in ["codex", "claude", "pi", "opencode", "antigravity"] {
        let full = json!({"source": source});
        let compact = json!({"source": source, "sessionFormat": "orka-transcript-v1"});
        assert!(accepted(&full, &sources), "{source}");
        assert_eq!(
            accepted(&compact, &sources),
            !matches!(source, "opencode" | "antigravity"),
            "{source}"
        );
        assert!(accepted(&compact, &every), "{source}");
        // `assistantSources` does not replace the source's own capability.
        assert_eq!(
            accepted(&compact, &json!({"assistantSources": 1})),
            !snapshot_source(source),
            "{source}"
        );
    }
}

#[test]
fn automatic_sessions_wait_until_the_service_stores_them_as_sync_sends_them() {
    use serde_json::json;
    let waits = |source: &str, capabilities: Value| {
        automatic_wait(&json!({"source": source}), &capabilities).is_some()
    };
    for source in ["codex", "claude"] {
        assert!(!waits(source, json!({})), "{source}");
    }
    for source in SOURCES {
        let key = capability(source).unwrap();
        let mut own = json!({});
        own[key] = json!(1);
        let mut compact = own.clone();
        compact["teamCompactSessions"] = json!(1);
        let mut every = compact.clone();
        every["assistantSources"] = json!(1);
        assert!(waits(
            source,
            json!({"teamCompactSessions": 1, "assistantSources": 1})
        ));
        // Pi is shared automatically only as a compact transcript.
        assert_eq!(waits(source, own.clone()), source == "pi", "{source}");
        assert_eq!(waits(source, compact), source != "pi", "{source}");
        assert!(!waits(source, every), "{source}");
        assert_eq!(
            automatic_wait(&json!({"source": source}), &own),
            (source == "pi").then(|| automatic_service_upgrade(source).unwrap())
        );
    }
    // A session already compacted waits like one that would be.
    let queued = json!({"source": "opencode", "sessionFormat": "orka-transcript-v1"});
    assert!(automatic_wait(&queued, &json!({"openCodeSessions": 1})).is_some());
    assert_ne!(
        automatic_service_upgrade("opencode"),
        service_upgrade("opencode")
    );
}
