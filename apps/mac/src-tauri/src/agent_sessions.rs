//! Agents whose sessions Orka shares as snapshots, selected or automatic. The
//! agent keeps the original; Orka never writes or deletes its history.
use crate::db::{self, Result};
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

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

/// Whether automatic sharing can send this source's sessions to a service with
/// these capabilities. Sync sends a session compact whenever the service
/// compacts team sessions. Pi is shared automatically only that way: its
/// complete tree needs the person's consent for each share.
fn automatic(source: &str, compact: bool, capabilities: &Value) -> bool {
    let compact = compact || capabilities["teamCompactSessions"] == 1;
    accepts(source, compact, capabilities) && (source != "pi" || compact)
}

/// Whether the service stores a session queued by automatic sharing as sync
/// would send it. One it cannot store is dropped instead of sent: an older
/// service answers it with a server error, which would hold every project.
pub(crate) fn automatic_accepted(resource: &Value, capabilities: &Value) -> bool {
    automatic(
        resource["source"].as_str().unwrap_or(""),
        crate::team_compact_session::compact(resource),
        capabilities,
    )
}

const SERVICE: &str = "automaticSessionService";

/// Remember what the service stores, as each sync learns it. A scan cannot ask
/// the service, and it queues an agent's sessions only once the service is
/// known to store them.
pub(crate) fn remember_service(
    db: &rusqlite::Connection,
    origin: &str,
    capabilities: &Value,
) -> Result<()> {
    if !capabilities.is_object() {
        return Ok(());
    }
    let mut stored = json!({});
    for key in SOURCES
        .iter()
        .filter_map(|source| capability(source))
        .chain(["teamCompactSessions", "assistantSources"])
    {
        stored[key] = json!(u8::from(capabilities[key] == 1));
    }
    let service = json!({"origin":origin,"capabilities":stored});
    if db::get(db, SERVICE)? != service {
        db::set(db, SERVICE, &service)?;
    }
    Ok(())
}

/// Whether automatic sharing includes this agent's sessions: only while the
/// configured service was last seen storing them. Until then they stay
/// private and unqueued.
pub(crate) fn shared_automatically(db: &rusqlite::Connection, source: &str) -> Result<bool> {
    let service = db::get(db, SERVICE)?;
    Ok(service["origin"] == db::get(db, "config")?["apiUrl"]
        && automatic(source, false, &service["capabilities"]))
}

fn since_key(project: &str) -> String {
    format!("automaticSessionsSince:{project}")
}

/// When automatic sharing of agent sessions started for this project: the
/// first sync with it on, recorded then. Only sessions created or continued
/// since are shared automatically; earlier ones can be shared by hand.
pub(crate) fn automatic_since(db: &rusqlite::Connection, project: &str) -> Result<i64> {
    let key = since_key(project);
    if let Some(since) = db::get(db, &key)?.as_i64() {
        return Ok(since);
    }
    let now = chrono::Utc::now().timestamp_millis();
    db::set(db, &key, &json!(now))?;
    Ok(now)
}

/// A sync with automatic sharing off forgets when it started, so turning it on
/// again shares only what comes after.
pub(crate) fn stop_automatic(db: &rusqlite::Connection, project: &str) -> Result<()> {
    db.execute("DELETE FROM meta WHERE key=?", [since_key(project)])
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The first record of a session file: Pi's session header, or the header Orka
/// writes for an OpenCode or Antigravity mirror.
pub(crate) fn header(path: &Path) -> Value {
    let Ok(file) = fs::File::open(path) else {
        return Value::Null;
    };
    let mut line = String::new();
    if BufReader::new(file.take(1024 * 1024))
        .read_line(&mut line)
        .is_err()
    {
        return Value::Null;
    }
    serde_json::from_str(&line).unwrap_or_default()
}

/// Whether an OpenCode session is a subagent's: OpenCode gives those a
/// parent, and lists only top-level sessions. Pi's subagents keep no session.
pub(crate) fn subagent(source: &str, header: &Value) -> bool {
    source == "opencode" && header["info"]["parentID"].is_string()
}

/// When the agent last wrote this session, in milliseconds: Pi appends to its
/// own file, OpenCode stamps each export, and Antigravity's conversation file
/// changes with each step. `None` when that cannot be read.
pub(crate) fn last_activity(
    db: &rusqlite::Connection,
    source: &str,
    native_id: &str,
    path: &Path,
    header: &Value,
) -> Result<Option<i64>> {
    Ok(match source {
        "opencode" => header["info"]["time"]["updated"].as_i64(),
        "antigravity" => db::get(db, &format!("antigravityMirror:{native_id}"))?["file"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|file| file[1].as_str()?.parse::<i128>().ok())
            .max()
            .map(|nanos| (nanos / 1_000_000) as i64),
        _ => fs::metadata(path)
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|time| time.as_millis() as i64),
    })
}

/// Where a Pi, OpenCode or Antigravity session's turns came from.
pub(crate) struct Lineage {
    /// The shared sessions it carries turns from. The service hides it from
    /// anyone who cannot read all of them, as it does for a copy it makes.
    pub(crate) sources: Vec<Value>,
    /// False when part of its history is a private copy or cannot be traced,
    /// so it is never shared automatically.
    pub(crate) known: bool,
}

/// The lineage of a session: the shared session a copy or continuation was
/// opened from, the session the agent forked it from, and theirs in turn.
pub(crate) fn lineage(
    db: &rusqlite::Connection,
    project: &str,
    id: &str,
    source: &str,
    logical: &str,
    native_id: &str,
    header: &Value,
) -> Result<Lineage> {
    let mut walk = Walk {
        db,
        project,
        lineage: Lineage {
            sources: Vec::new(),
            known: true,
        },
        seen: HashSet::from([id.to_owned(), format!("{source}:{native_id}")]),
    };
    walk.session(Some(id), source, Some(logical), native_id, header)?;
    Ok(walk.lineage)
}

struct Walk<'a> {
    db: &'a rusqlite::Connection,
    project: &'a str,
    lineage: Lineage,
    seen: HashSet<String>,
}

impl Walk<'_> {
    fn add(&mut self, id: Value) {
        if !self.lineage.sources.contains(&id) {
            self.lineage.sources.push(id);
        }
    }

    /// Whether this step is new. A long or circular history is not traced.
    fn visit(&mut self, key: String) -> bool {
        if self.seen.len() > 64 {
            self.lineage.known = false;
            return false;
        }
        self.seen.insert(key)
    }

    fn session(
        &mut self,
        id: Option<&str>,
        source: &str,
        logical: Option<&str>,
        native_id: &str,
        header: &Value,
    ) -> Result<()> {
        // Sources a continuation was opened with, as the session launcher and
        // handoffs record them.
        for known in crate::native::session_sources(self.db, self.project, native_id)?
            .as_array()
            .into_iter()
            .flatten()
        {
            self.add(known.clone());
        }
        if let Some(id) = id {
            if let Some(parent) = crate::session_forks::info(self.db, id)?["parentId"].as_str() {
                self.resource(parent, None)?;
            }
        }
        // A handoff continues a session at `<agent>/forks/<parent>/...`.
        let parts = logical.unwrap_or("").split('/').collect::<Vec<_>>();
        if parts.len() == 5 && parts[1] == "forks" && uuid::Uuid::parse_str(parts[2]).is_ok() {
            self.resource(parts[2], None)?;
        }
        match source {
            "opencode" => {
                if let Some(parent) = header["info"]["fork"]["sessionID"].as_str() {
                    let path =
                        crate::opencode_sessions::directory()?.join(format!("{parent}.jsonl"));
                    self.native(source, parent, &path)?;
                }
            }
            "pi" => {
                if let Some(parent) = header["parentSession"].as_str() {
                    let path = Path::new(parent);
                    if path.starts_with(crate::pi_sessions::copy_directory()?) {
                        self.lineage.known = false;
                    }
                    let parent = self::header(path);
                    match parent["id"]
                        .as_str()
                        .filter(|_| parent["type"] == "session")
                    {
                        Some(id) => self.native(source, id, path)?,
                        None => self.lineage.known = false,
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// A session the agent forked this one from.
    fn native(&mut self, source: &str, native_id: &str, path: &Path) -> Result<()> {
        if !self.visit(format!("{source}:{native_id}")) {
            return Ok(());
        }
        let bound = db::rows(
            self.db,
            "SELECT value FROM bindings WHERE project=? AND json_extract(value,'$.nativeId')=? AND json_extract(value,'$.base.source')=?",
            &[&self.project, &native_id, &source],
        )?;
        if let Some(id) = bound
            .first()
            .and_then(|binding| binding["base"]["resourceId"].as_str())
        {
            return self.resource(id, Some(path));
        }
        let header = self::header(path);
        if header.is_null() {
            self.lineage.known = false;
            return Ok(());
        }
        self.session(None, source, None, native_id, &header)
    }

    /// A session resource this one carries turns from.
    fn resource(&mut self, id: &str, path: Option<&Path>) -> Result<()> {
        if !self.visit(id.to_owned()) {
            return Ok(());
        }
        let cached = db::rows(self.db, "SELECT value FROM resources WHERE id=?", &[&id])?
            .into_iter()
            .next()
            .unwrap_or(Value::Null);
        let binding = crate::indexer::binding(self.db, id)?;
        if crate::pi_sessions::is_private_copy(&binding) {
            // A private copy carries the shared session it was opened from.
            self.lineage.known = false;
            if let Some(origin) = binding["piCopyOrigin"].as_str() {
                self.resource(origin, None)?;
            }
            return Ok(());
        }
        if cached.is_null() {
            // Not cached here, so it cannot be named as a source.
            self.lineage.known = false;
            return Ok(());
        }
        if cached["revision"]
            .as_u64()
            .is_some_and(|revision| revision > 0)
        {
            self.add(json!(id));
            for known in cached["contextSources"].as_array().into_iter().flatten() {
                self.add(known.clone());
            }
        }
        // A session of this Mac also carries its own lineage, which a revision
        // shared before Orka recorded it may lack.
        let Some(native_id) = binding["nativeId"].as_str() else {
            return Ok(());
        };
        let source = cached["source"].as_str().unwrap_or("");
        let own = binding["paths"][0].as_str().map(PathBuf::from);
        let path = own.as_deref().or(path);
        let header = path.map(self::header).unwrap_or_default();
        self.session(
            Some(id),
            source,
            cached["logicalPath"].as_str(),
            native_id,
            &header,
        )
    }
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
fn automatic_sharing_sends_only_what_the_service_stores_as_sync_sends_it() {
    let sends = |source: &str, capabilities: Value| {
        automatic_accepted(&json!({"source": source}), &capabilities)
    };
    for source in ["codex", "claude"] {
        assert!(sends(source, json!({})), "{source}");
    }
    for source in SOURCES {
        let key = capability(source).unwrap();
        let mut own = json!({});
        own[key] = json!(1);
        let mut compact = own.clone();
        compact["teamCompactSessions"] = json!(1);
        let mut every = compact.clone();
        every["assistantSources"] = json!(1);
        assert!(!sends(
            source,
            json!({"teamCompactSessions": 1, "assistantSources": 1})
        ));
        // Pi is shared automatically only as a compact transcript.
        assert_eq!(sends(source, own.clone()), source != "pi", "{source}");
        assert_eq!(sends(source, compact), source == "pi", "{source}");
        assert!(sends(source, every), "{source}");
    }
    // A session already compacted needs what a compacted one does.
    let queued = json!({"source": "opencode", "sessionFormat": "orka-transcript-v1"});
    assert!(!automatic_accepted(
        &queued,
        &json!({"openCodeSessions": 1})
    ));
}
