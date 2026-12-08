//! Agents whose sessions Orka shares only as explicitly selected snapshots.
//! The agent keeps the original; Orka never writes or deletes its history.
use serde_json::Value;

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
    let source = resource["source"].as_str().unwrap_or("");
    supported(source, capabilities)
        && (!matches!(source, "opencode" | "antigravity")
            || !crate::team_compact_session::compact(resource)
            || capabilities["assistantSources"] == 1)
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
