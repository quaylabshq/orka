//! Automatic sharing of Pi, OpenCode and Antigravity sessions, end to end
//! against a loopback service that stores what this Mac sends.
use super::handoff_tests::signed_in;
use super::selective_sharing_tests::{
    bindings_for, prepare, queued_for, released_deletion, share_sessions_automatically,
    AgentSession,
};
use super::*;
use crate::{agent_sessions, team_compact_session};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

const PUSH: &str = "POST /v2/sync/push";

/// A loopback Orka service that stores each pushed session as the revision
/// after its base, as the service does when nothing else changed it. A push it
/// cannot store fails with a server error.
struct Echo {
    url: String,
    capabilities: Arc<Mutex<Value>>,
    pushed: Arc<Mutex<Vec<Value>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Echo {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Echo {
    async fn start(owner: &Value, capabilities: Value) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let capabilities = Arc::new(Mutex::new(capabilities));
        let pushed = Arc::new(Mutex::new(Vec::new()));
        let (current, stored, owner) = (capabilities.clone(), pushed.clone(), owner.clone());
        let task = tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let mut stream = BufReader::new(stream);
                let mut line = String::new();
                if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
                    continue;
                }
                let route = line.trim_end().trim_end_matches(" HTTP/1.1").to_owned();
                let mut length = 0;
                loop {
                    line.clear();
                    if stream.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((name, value)) = line.split_once(':') {
                        if name.eq_ignore_ascii_case("content-length") {
                            length = value.trim().parse().unwrap();
                        }
                    }
                }
                let mut body = vec![0; length];
                stream.read_exact(&mut body).await.unwrap();
                let body = serde_json::from_slice(&body).unwrap_or_default();
                let capabilities = current.lock().unwrap().clone();
                let (status, value) = answer(&route, &body, &capabilities, &owner, &stored);
                let payload = value.to_string();
                let response = format!("HTTP/1.1 {status} Test\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{payload}", payload.len());
                let _ = stream.get_mut().write_all(response.as_bytes()).await;
                let _ = stream.get_mut().shutdown().await;
            }
        });
        Self {
            url,
            capabilities,
            pushed,
            task,
        }
    }

    fn update(&self, capabilities: Value) {
        *self.capabilities.lock().unwrap() = capabilities;
    }

    /// Every push of this source's sessions, stored or not.
    fn pushed(&self, source: &str) -> Vec<Value> {
        self.pushed
            .lock()
            .unwrap()
            .iter()
            .filter(|resource| resource["source"] == source)
            .cloned()
            .collect()
    }
}

fn answer(
    route: &str,
    body: &Value,
    capabilities: &Value,
    owner: &Value,
    pushed: &Mutex<Vec<Value>>,
) -> (u16, Value) {
    match route {
        "GET /v2/projects/capabilities" => (200, capabilities.clone()),
        "GET /v2/cloud/session-preferences" => (200, json!({"includeToolCalls":false})),
        "POST /v2/sessions/reconcile" => (200, json!({"status":"cancelled"})),
        "POST /v2/cloud/team-session-blobs" => {
            let bytes = STANDARD.decode(body["content"].as_str().unwrap()).unwrap();
            let file = json!({"path":"transcript.json.gz","size":bytes.len(),"hash":db::digest(&bytes),"executable":false});
            (
                200,
                json!({"sessionFormat":"orka-transcript-v1","file":file}),
            )
        }
        PUSH => {
            let mut resource = body["resource"].clone();
            pushed.lock().unwrap().push(resource.clone());
            if !agent_sessions::accepted(&resource, capabilities) {
                return (500, json!({"error":"Unknown tool"}));
            }
            resource["revision"] = json!(body["baseRevision"].as_u64().unwrap() + 1);
            resource["projectId"] = body["projectId"].clone();
            resource["owner"] = owner.clone();
            (
                200,
                json!({"event":{"resource":resource,"conflicts":[]},"conflict":false}),
            )
        }
        _ if route == "POST /v2/devices" || route.starts_with("PUT /v2/blobs/") => (200, json!({})),
        _ => (404, json!({"error":"Not found"})),
    }
}

/// A service that stores this source's sessions in the form sync sends them.
fn service_for(source: &str, compact: bool) -> Value {
    let mut capabilities = json!({"selectedSharing":1});
    capabilities[agent_sessions::capability(source).unwrap()] = json!(1);
    if compact {
        capabilities["teamCompactSessions"] = json!(1);
        capabilities["sessionUploadReconcile"] = json!(1);
        capabilities["assistantSources"] = json!(1);
    }
    capabilities
}

/// A signed-in Mac whose project shares sessions automatically.
async fn connected(capabilities: Value) -> (Fixture, Echo, String) {
    let mut f = Fixture::new();
    prepare(&mut f);
    f.db = db::open().unwrap();
    // A Codex session with a conversation a compact transcript can read.
    let codex = native::codex_home().unwrap().join("sessions");
    for entry in fs::read_dir(&codex).unwrap() {
        let path = entry.unwrap().path();
        let mut records = native::complete_records(&fs::read(&path).unwrap()).unwrap();
        for record in &mut records[1..] {
            let kind = if record["payload"]["role"] == "user" {
                "input_text"
            } else {
                "output_text"
            };
            record["payload"]["content"][0]["type"] = json!(kind);
        }
        fs::write(&path, native::encode(&records)).unwrap();
    }
    let owner = db::get(&f.db, "user").unwrap();
    let service = Echo::start(&owner, capabilities).await;
    signed_in(&mut f, &service.url);
    share_sessions_automatically(&mut f);
    (f, service, owner.as_str().unwrap().to_owned())
}

/// One sync of the project: its scan, then its uploads. True while an upload
/// waits for a later pass.
async fn sync_once(f: &Fixture, owner: &str) -> bool {
    indexer::scan(&f.db, &f.project).unwrap();
    sync::drain_outbox_once(owner, &f.project).await.unwrap()
}

/// Let the sync interval pass, so the next sync refreshes the OpenCode and
/// Antigravity mirrors.
fn later(f: &Fixture) {
    f.db.execute(
        "DELETE FROM meta WHERE key LIKE 'sessionMirrorsRefreshed:%'",
        [],
    )
    .unwrap();
}

fn shared(f: &Fixture, id: &str) -> Value {
    f.resources()
        .into_iter()
        .find(|resource| resource["resourceId"] == id)
        .unwrap()
}

fn waiting(f: &Fixture, id: &str) -> Vec<Value> {
    db::rows(
        &f.db,
        "SELECT json_object('value',json(value),'error',error) FROM outbox WHERE json_extract(value,'$.resource.resourceId')=?",
        &[&id],
    )
    .unwrap()
}

#[tokio::test]
async fn automatic_sharing_sends_each_change_of_an_agent_session_once() {
    for source in agent_sessions::SOURCES {
        for compact in [false, true] {
            let case = format!("{source}, compact {compact}");
            let (mut f, service, owner) = connected(service_for(source, compact)).await;
            let session = AgentSession::start(&f, source);
            let id = session.resource_id(&f);
            if source == "pi" {
                // Another folder's Pi session belongs to another project.
                let elsewhere = f._home.path().join("elsewhere");
                fs::create_dir_all(&elsewhere).unwrap();
                let other = uuid::Uuid::new_v4().to_string();
                fs::write(
                    crate::pi_sessions::directory()
                        .unwrap()
                        .join(format!("{other}.jsonl")),
                    native::encode(&[
                        json!({"type":"session","version":3,"id":other,"cwd":elsewhere}),
                        json!({"type":"message","id":"root","parentId":null,"message":{"role":"user","content":"Elsewhere"}}),
                    ]),
                )
                .unwrap();
                // Pi is shared automatically only once a sync has seen that
                // the service compacts sessions.
                sync_once(&f, &owner).await;
                assert_eq!(service.pushed("pi"), Vec::<Value>::new(), "{case}");
            }
            assert!(!sync_once(&f, &owner).await, "{case}");
            assert_eq!(f.outbox(), Vec::<Value>::new(), "{case}");
            if source == "pi" && !compact {
                // The complete Pi tree is shared only with consent.
                assert_eq!(service.pushed("pi"), Vec::<Value>::new(), "{case}");
                assert_eq!(bindings_for(&f, "pi"), Vec::<Value>::new(), "{case}");
                continue;
            }
            let pushed = service.pushed(source);
            assert_eq!(pushed.len(), 1, "{case}");
            assert_eq!(pushed[0]["resourceId"], id, "{case}");
            assert_eq!(team_compact_session::compact(&pushed[0]), compact, "{case}");
            let first = shared(&f, &id);
            assert_eq!(first["revision"], 1, "{case}");
            let binding = indexer::binding(&f.db, &id).unwrap();
            assert_eq!(binding["base"], first, "{case}");
            assert_eq!(binding["nativeId"], session.id, "{case}");
            assert_eq!(binding["paths"], json!([]), "{case}");
            let row = session.listed(&f).unwrap();
            assert_eq!(row["revision"], 1, "{case}");
            assert!(row["localChanges"].is_null(), "{case}");
            assert_eq!(
                indexer::binding(&f.db, &id).unwrap()["lastSeenHash"],
                session.native_manifest(&f),
                "{case}"
            );

            // An unchanged session is not sent again by later syncs, a pull of
            // what was shared or a restart.
            for _ in 0..2 {
                later(&f);
                sync::materialize(&f.db, &f.project, &first).unwrap();
                f.db = db::open().unwrap();
                assert!(!sync_once(&f, &owner).await, "{case}");
            }
            assert_eq!(service.pushed(source).len(), 1, "{case}");
            assert_eq!(indexer::binding(&f.db, &id).unwrap(), binding, "{case}");

            // A new turn is the next revision of the same session.
            session.write(&f, &["First turn", "Second turn"]);
            later(&f);
            assert!(!sync_once(&f, &owner).await, "{case}");
            let pushed = service.pushed(source);
            assert_eq!(pushed.len(), 2, "{case}");
            let second = shared(&f, &id);
            assert_eq!(second["revision"], 2, "{case}");
            assert_eq!(second["logicalPath"], first["logicalPath"], "{case}");
            assert_ne!(second["files"], first["files"], "{case}");
            let bindings = bindings_for(&f, source);
            assert_eq!(bindings.len(), 1, "{case}");
            assert_eq!(bindings[0]["base"], second, "{case}");
            let row = session.listed(&f).unwrap();
            assert_eq!(row["revision"], 2, "{case}");
            assert!(row["localChanges"].is_null(), "{case}");
            later(&f);
            assert!(!sync_once(&f, &owner).await, "{case}");
            assert_eq!(service.pushed(source).len(), 2, "{case}");
            // Codex sessions are shared as before.
            assert_eq!(service.pushed("codex").len(), 1, "{case}");
        }
    }
}

#[tokio::test]
async fn only_when_asked_sync_shares_no_agent_session() {
    for source in agent_sessions::SOURCES {
        let (mut f, service, owner) = connected(service_for(source, true)).await;
        f.project["sharing"]["session"] = json!(false);
        db::upsert(
            &f.db,
            "projects",
            f.project["id"].as_str().unwrap(),
            "",
            &f.project,
        )
        .unwrap();
        let session = AgentSession::start(&f, source);
        for _ in 0..2 {
            later(&f);
            sync_once(&f, &owner).await;
        }
        assert_eq!(service.pushed(source), Vec::<Value>::new(), "{source}");
        assert_eq!(queued_for(&f, source), Vec::<Value>::new(), "{source}");
        assert!(session.listed(&f).is_some(), "{source}");
    }
}

#[tokio::test]
async fn agent_sessions_wait_for_a_service_that_stores_them_while_other_work_syncs() {
    for source in agent_sessions::SOURCES {
        let older = json!({"selectedSharing":1,"teamCompactSessions":1,"sessionUploadReconcile":1});
        let mut released = older.clone();
        released[agent_sessions::capability(source).unwrap()] = json!(1);
        let (f, service, owner) = connected(older).await;
        let session = AgentSession::start(&f, source);
        let id = session.resource_id(&f);
        let upgrade = agent_sessions::automatic_service_upgrade(source).unwrap();
        // Pi is queued once the first sync has seen the service compact.
        if source == "pi" {
            sync_once(&f, &owner).await;
        }
        assert!(sync_once(&f, &owner).await, "{source}");
        let queued = waiting(&f, &id);
        assert_eq!(queued.len(), 1, "{source}");
        assert_eq!(queued[0]["error"], upgrade, "{source}");
        // Nothing was sent for the session, and the rest of the project synced.
        assert_eq!(service.pushed(source), Vec::<Value>::new(), "{source}");
        assert_eq!(service.pushed("codex").len(), 1, "{source}");
        assert!(f
            .resources()
            .iter()
            .any(|resource| resource["source"] == "codex" && resource["revision"] == 1));

        // A new turn meanwhile does not add another upload.
        session.write(&f, &["First turn", "Second turn"]);
        later(&f);
        assert!(sync_once(&f, &owner).await, "{source}");
        assert_eq!(waiting(&f, &id), queued, "{source}");

        // A compact OpenCode or Antigravity transcript also needs
        // `assistantSources`.
        service.update(released.clone());
        if source != "pi" {
            assert!(sync_once(&f, &owner).await, "{source}");
            assert_eq!(waiting(&f, &id), queued, "{source}");
            let mut current = released.clone();
            current["assistantSources"] = json!(1);
            service.update(current);
        }

        // Once the service stores it, the waiting session is sent, then the
        // turn it missed.
        assert!(!sync_once(&f, &owner).await, "{source}");
        assert_eq!(shared(&f, &id)["revision"], 1, "{source}");
        assert!(!sync_once(&f, &owner).await, "{source}");
        assert_eq!(service.pushed(source).len(), 2, "{source}");
        assert_eq!(f.outbox(), Vec::<Value>::new(), "{source}");
        assert_eq!(shared(&f, &id)["revision"], 2, "{source}");
        assert!(session.listed(&f).unwrap()["localChanges"].is_null());
    }
}

#[tokio::test]
async fn an_agent_session_cached_without_its_native_identity_is_adopted_without_a_loop() {
    for source in agent_sessions::SOURCES {
        for compact in [false, true] {
            if source == "pi" && !compact {
                continue;
            }
            let case = format!("{source}, compact {compact}");
            let (f, service, owner) = connected(service_for(source, compact)).await;
            // A sync has seen whether the service compacts sessions.
            sync_once(&f, &owner).await;
            let session = AgentSession::start(&f, source);
            let id = session.resource_id(&f);
            // An earlier version shared the session and cached it on its next
            // pull without recording which session it came from.
            let found = session.discovered(&f).unwrap();
            let path = PathBuf::from(found["paths"][0].as_str().unwrap());
            let files = crate::history::session_content(source, &path, Some(&f.root))
                .unwrap()
                .persist()
                .unwrap();
            let mut earlier = json!({"resourceId":id,"projectId":f.project["id"],"kind":"session","source":source,"logicalPath":found["resource"]["logicalPath"],"title":"Agent session","owner":owner,"revision":1,"deleted":false,"files":files});
            if compact {
                let records = native::complete_records(&fs::read(&path).unwrap()).unwrap();
                team_compact_session::prepare(&mut earlier, &records, false, None).unwrap();
            }
            sync::apply_event(&f.db, &json!({"resource":earlier,"conflicts":[]})).unwrap();
            sync::materialize(&f.db, &f.project, &earlier).unwrap();
            assert!(indexer::binding(&f.db, &id).unwrap()["nativeId"].is_null());

            // A full snapshot that matches the session is kept as it is. A
            // compact one cannot be compared, so the session is sent once.
            let mut adopted = Value::Null;
            for pass in 0..3 {
                later(&f);
                assert!(!sync_once(&f, &owner).await, "{case}");
                let latest = shared(&f, &id);
                sync::materialize(&f.db, &f.project, &latest).unwrap();
                let binding = indexer::binding(&f.db, &id).unwrap();
                if pass > 0 {
                    assert_eq!(binding, adopted, "{case}");
                }
                adopted = binding;
            }
            let sent = usize::from(compact);
            assert_eq!(service.pushed(source).len(), sent, "{case}");
            assert_eq!(adopted["nativeId"].is_string(), compact, "{case}");

            // Its next turn is the next revision, and the session is adopted.
            session.write(&f, &["First turn", "Second turn"]);
            for _ in 0..3 {
                later(&f);
                assert!(!sync_once(&f, &owner).await, "{case}");
                sync::materialize(&f.db, &f.project, &shared(&f, &id)).unwrap();
            }
            assert_eq!(service.pushed(source).len(), sent + 1, "{case}");
            assert_eq!(shared(&f, &id)["revision"], 2 + sent, "{case}");
            let binding = indexer::binding(&f.db, &id).unwrap();
            assert_eq!(binding["nativeId"], session.id, "{case}");
            assert_eq!(binding["paths"], json!([]), "{case}");
            assert!(session.listed(&f).unwrap()["localChanges"].is_null());
        }
    }
}

#[tokio::test]
async fn an_opencode_copy_of_a_teammates_session_is_shared_once_continued_from_its_cached_revision()
{
    let (f, service, owner) = connected(service_for("opencode", true)).await;
    let project = f.project["id"].as_str().unwrap().to_owned();
    let teammate = uuid::Uuid::new_v4().to_string();
    let parent = json!({"resourceId":uuid::Uuid::new_v4(),"projectId":project,"kind":"session","source":"opencode","logicalPath":"opencode/ses_teammate1","title":"Teammate session","owner":teammate,"revision":3,"deleted":false,"files":[]});
    db::upsert(
        &f.db,
        "resources",
        parent["resourceId"].as_str().unwrap(),
        &project,
        &parent,
    )
    .unwrap();
    // Opening a teammate's session imports a copy into OpenCode under a new ID
    // and records its mirror.
    let copy = AgentSession::start(&f, "opencode");
    let mirror = PathBuf::from(copy.discovered(&f).unwrap()["paths"][0].as_str().unwrap());
    let mut base = parent.clone();
    base["resourceId"] = json!(uuid::Uuid::new_v4());
    crate::session_forks::record(
        &f.db,
        &parent,
        &json!({"base":base,"nativeId":copy.id,"paths":[mirror]}),
        "terminal",
    )
    .unwrap();
    let id = copy.resource_id(&f);
    let opened = indexer::binding(&f.db, &id).unwrap();

    // The copy is only read so far, so nothing is shared.
    for _ in 0..2 {
        later(&f);
        assert!(!sync_once(&f, &owner).await);
    }
    assert_eq!(service.pushed("opencode"), Vec::<Value>::new());

    // Continued here, it is this person's own session, never the teammate's.
    copy.write(&f, &["First turn", "Continued here"]);
    later(&f);
    assert!(!sync_once(&f, &owner).await);
    let pushed = service.pushed("opencode");
    assert_eq!(pushed.len(), 1);
    assert_eq!(pushed[0]["resourceId"], id);
    assert_eq!(pushed[0]["logicalPath"], format!("opencode/{}", copy.id));
    assert_eq!(shared(&f, &id)["revision"], 1);
    assert_eq!(
        shared(&f, parent["resourceId"].as_str().unwrap())["revision"],
        3
    );

    // The next turn continues from the revision this Mac received, while the
    // binding keeps the base and mirror it was opened with.
    copy.write(&f, &["First turn", "Continued here", "Again"]);
    later(&f);
    assert!(!sync_once(&f, &owner).await);
    assert_eq!(service.pushed("opencode").len(), 2);
    assert_eq!(shared(&f, &id)["revision"], 2);
    let binding = indexer::binding(&f.db, &id).unwrap();
    assert_eq!(binding["base"], opened["base"]);
    assert_eq!(binding["paths"], json!([mirror]));

    // Losing the copy deletes nothing. After a downgrade, Orka 0.3.34 still
    // sends only the deletion it sent before the copy was shared, which the
    // service refuses.
    copy.remove(&f);
    later(&f);
    assert!(!sync_once(&f, &owner).await);
    assert!(!mirror.exists());
    assert_eq!(service.pushed("opencode").len(), 2);
    assert_eq!(f.outbox(), Vec::<Value>::new());
    assert_eq!(shared(&f, &id)["deleted"], false);
    let released = released_deletion(&f, &binding).unwrap();
    assert_eq!(Some(released), released_deletion(&f, &opened));
}

#[tokio::test]
async fn a_failing_opencode_export_is_retried_at_a_later_refresh_without_holding_the_project() {
    let (f, service, owner) = connected(service_for("opencode", true)).await;
    let session = AgentSession::start(&f, "opencode");
    let fixtures = f._home.path().join("opencode-fixtures");
    fs::write(fixtures.join(format!("{}.fail", session.id)), "").unwrap();
    let errors = || {
        db::rows(
            &f.db,
            "SELECT json_object('source',source,'error',error) FROM errors",
            &[],
        )
        .unwrap()
    };

    // The session is skipped for this sync. Nothing records an error that
    // would hold the project, and the rest of it syncs.
    assert!(!sync_once(&f, &owner).await);
    assert_eq!(service.pushed("opencode"), Vec::<Value>::new());
    assert_eq!(service.pushed("codex").len(), 1);
    assert_eq!(errors(), Vec::<Value>::new());

    // The export is tried again at the next refresh, not on every sync.
    fs::remove_file(fixtures.join(format!("{}.fail", session.id))).unwrap();
    assert!(!sync_once(&f, &owner).await);
    assert_eq!(service.pushed("opencode"), Vec::<Value>::new());
    later(&f);
    assert!(!sync_once(&f, &owner).await);
    assert_eq!(service.pushed("opencode").len(), 1);
    assert_eq!(errors(), Vec::<Value>::new());
}

#[test]
fn a_slow_opencode_export_cannot_hold_a_refresh_past_its_deadline() {
    let f = Fixture::new();
    let template = AgentSession::start(&f, "opencode");
    let fixtures = f._home.path().join("opencode-fixtures");
    let export = fs::read_to_string(fixtures.join(format!("{}.json", template.id))).unwrap();
    let listed: Vec<Value> =
        serde_json::from_slice(&fs::read(fixtures.join("list.json")).unwrap()).unwrap();
    // A slow session listed before a quick one.
    let [slow, quick] = [(); 2].map(|_| format!("ses_{}", uuid::Uuid::new_v4().simple()));
    let mut list = Vec::new();
    for id in [&slow, &quick] {
        fs::write(
            fixtures.join(format!("{id}.json")),
            export.replace(&template.id, id),
        )
        .unwrap();
        let mut entry = listed[0].clone();
        entry["id"] = json!(id);
        list.push(entry);
    }
    fs::write(fixtures.join("list.json"), json!(list).to_string()).unwrap();
    template.touch_opencode(&f, "two sessions");
    fs::write(fixtures.join(format!("{slow}.sleep")), "10").unwrap();
    let mirrored = |id: &str| {
        crate::opencode_sessions::directory()
            .unwrap()
            .join(format!("{id}.jsonl"))
            .exists()
    };
    let refresh = || {
        let started = Instant::now();
        let result = crate::opencode_sessions::refresh(
            &f.db,
            &f.root,
            &|_: &Path| true,
            Some(started + Duration::from_secs(2)),
        );
        (result, started.elapsed())
    };

    // The slow export is stopped at the deadline, and no other export starts.
    let (result, took) = refresh();
    assert!(result.unwrap_err().contains("did not respond in time"));
    assert!(took < Duration::from_secs(5), "{took:?}");
    assert!(!mirrored(&slow) && !mirrored(&quick));

    // The next refresh exports the other session first.
    let (result, took) = refresh();
    assert!(result.is_err());
    assert!(took < Duration::from_secs(5), "{took:?}");
    assert!(mirrored(&quick) && !mirrored(&slow));

    // Once it answers in time, the session is mirrored too.
    fs::remove_file(fixtures.join(format!("{slow}.sleep"))).unwrap();
    assert_eq!(refresh().0, Ok(true));
    assert!(mirrored(&slow));
}

#[tokio::test]
async fn a_sync_refreshes_agent_mirrors_at_most_once_per_interval_and_the_library_always_does() {
    let (f, _service, _owner) = connected(service_for("opencode", true)).await;
    let session = AgentSession::start(&f, "opencode");
    let calls = || {
        fs::read_to_string(f._home.path().join("opencode-fixtures/calls.log"))
            .unwrap_or_default()
            .lines()
            .count()
    };
    indexer::scan(&f.db, &f.project).unwrap();
    let after_first = calls();
    assert!(after_first > 0);
    assert_eq!(queued_for(&f, "opencode").len(), 1);

    // OpenCode wrote its database again, but the interval has not passed.
    session.touch_opencode(&f, "changed");
    indexer::scan(&f.db, &f.project).unwrap();
    assert_eq!(calls(), after_first);
    // The Library refreshes whenever it lists sessions.
    session.listed(&f).unwrap();
    assert_eq!(calls(), after_first + 1);
    session.touch_opencode(&f, "changed again");
    later(&f);
    indexer::scan(&f.db, &f.project).unwrap();
    assert_eq!(calls(), after_first + 2);
}

/// Run with `--ignored --nocapture`: an automatic sync of a project with 200
/// OpenCode sessions, 5 of which changed, against the fake OpenCode CLI.
#[tokio::test]
#[ignore]
async fn timing_an_automatic_sync_with_200_opencode_sessions() {
    let (f, service, owner) = connected(service_for("opencode", false)).await;
    let first = AgentSession::start(&f, "opencode");
    let fixtures = f._home.path().join("opencode-fixtures");
    let export = fs::read_to_string(fixtures.join(format!("{}.json", first.id))).unwrap();
    let ids: Vec<_> = (0..200).map(|n| format!("ses_timing{n:03}")).collect();
    let write = |updated: &[usize]| {
        let mut list = Vec::new();
        for (n, id) in ids.iter().enumerate() {
            let turn = if updated.contains(&n) { 2 } else { 1 };
            list.push(json!({"id":id,"title":"Listed","updated":turn,"directory":f.root}));
            let text = export
                .replace(&first.id, id)
                .replace("First turn", &format!("Turn {turn} of {id}"));
            fs::write(fixtures.join(format!("{id}.json")), text).unwrap();
        }
        fs::write(fixtures.join("list.json"), json!(list).to_string()).unwrap();
        first.touch_opencode(&f, &format!("{updated:?}"));
    };
    let calls = || {
        fs::read_to_string(fixtures.join("calls.log"))
            .unwrap_or_default()
            .lines()
            .count()
    };
    let timed = |label: &str| {
        let before = calls();
        let started = Instant::now();
        indexer::scan(&f.db, &f.project).unwrap();
        println!(
            "{label}: {:?}, {} OpenCode calls, {} queued",
            started.elapsed(),
            calls() - before,
            queued_for(&f, "opencode").len()
        );
    };

    write(&[]);
    timed("first automatic scan, 200 new sessions");
    let started = Instant::now();
    while !f.outbox().is_empty() {
        assert!(!sync::drain_outbox_once(&owner, &f.project).await.unwrap());
    }
    println!(
        "uploading 200 sessions: {:?} ({} pushed)",
        started.elapsed(),
        service.pushed("opencode").len()
    );
    timed("automatic scan within the interval, nothing changed");
    later(&f);
    timed("automatic scan after the interval, nothing changed");
    write(&[3, 50, 99, 150, 199]);
    timed("automatic scan within the interval, 5 changed");
    later(&f);
    timed("automatic scan after the interval, 5 changed");
    assert_eq!(queued_for(&f, "opencode").len(), 5);
    let started = Instant::now();
    session_list(&f);
    println!("Library refresh, nothing changed: {:?}", started.elapsed());
}

fn session_list(f: &Fixture) {
    crate::local_resources::catalog(&f.db, &f.project, "session").unwrap();
}

#[tokio::test]
async fn an_agent_session_removed_from_the_team_or_hidden_from_this_person_stays_private() {
    for change in ["deleted", "hidden"] {
        let (mut f, service, owner) = connected(service_for("opencode", true)).await;
        if change == "hidden" {
            f.project["governed"] = json!(true);
            f.project["role"] = json!("member");
            db::upsert(
                &f.db,
                "projects",
                f.project["id"].as_str().unwrap(),
                "",
                &f.project,
            )
            .unwrap();
        }
        let session = AgentSession::start(&f, "opencode");
        let id = session.resource_id(&f);
        assert!(!sync_once(&f, &owner).await, "{change}");
        assert_eq!(service.pushed("opencode").len(), 1, "{change}");

        // The next pull removes the session from the team, or hides it.
        let mut pulled = shared(&f, &id);
        pulled["revision"] = json!(2);
        if change == "deleted" {
            pulled["deleted"] = json!(true);
            pulled["files"] = json!([]);
        } else {
            pulled["access"] = json!({"mode":"hidden"});
        }
        sync::apply_event(&f.db, &json!({"resource":pulled,"conflicts":[]})).unwrap();
        // A pull leaves a hidden session's local files where they are.
        if change == "deleted" {
            sync::materialize(&f.db, &f.project, &pulled).unwrap();
        }

        // Later turns stay on this Mac.
        session.write(&f, &["First turn", "Second turn"]);
        for _ in 0..2 {
            later(&f);
            sync_once(&f, &owner).await;
        }
        assert_eq!(service.pushed("opencode").len(), 1, "{change}");
        assert_eq!(queued_for(&f, "opencode"), Vec::<Value>::new(), "{change}");
        assert_eq!(
            f.db.query_row("SELECT count(*) FROM drafts", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            0,
            "{change}"
        );
    }
}
