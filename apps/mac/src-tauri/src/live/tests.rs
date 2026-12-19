use super::*;

#[test]
fn only_a_running_native_turn_can_be_targeted_during_a_move() {
    let mut events = vec![
        json!({"type":"event_msg","payload":{"type":"task_complete"}}),
        json!({"type":"event_msg","payload":{"type":"task_started","turn_id":"active"}}),
        json!({"type":"response_item","payload":{"type":"turn_aborted"}}),
        json!({"type":"event_msg","payload":{"type":"item_completed"}}),
    ];
    assert_eq!(transcript::active_turn(&events), Some("active"));
    for end in ["turn_aborted", "task_complete"] {
        events.push(json!({"type":"event_msg","payload":{"type":end}}));
        assert_eq!(transcript::active_turn(&events), None);
        events.pop();
    }
}

#[test]
fn after_stop_recheck_the_room_claim_and_sender_before_starting() {
    let mut snapshot = json!({
        "room": {"roomId":"same","owner":true,"ownerId":"owner","canPrompt":true,
                 "members":[{"userId":"writer","canPrompt":true}]},
        "commands":[{"id":"next","authorId":"writer","status":"claimed"}]
    });
    let allowed = |view: &Value| relay::may_resume(view, "same", "next");
    assert!(allowed(&snapshot));
    assert!(!relay::may_resume(&snapshot, "other", "next"));
    assert!(!relay::may_resume(&snapshot, "same", "older"));
    snapshot["room"]["members"][0]["canPrompt"] = json!(false);
    assert!(!allowed(&snapshot));
    snapshot["commands"][0]["authorId"] = json!("owner");
    assert!(allowed(&snapshot));
    snapshot["commands"][0]["status"] = json!("unknown");
    assert!(!allowed(&snapshot));
    snapshot["commands"][0]["status"] = json!("claimed");
    snapshot["room"]["canPrompt"] = json!(false);
    assert!(!allowed(&snapshot));
}

fn local_host() -> Host {
    Host::new(
        Scope {
            account: "owner".into(),
            origin: "https://service.example".into(),
            project: "project".into(),
            device: "mac".into(),
            profile: "test".into(),
        },
        Value::Null,
        "agent".into(),
        "native".into(),
        "Session".into(),
        "resource".into(),
        None,
        None,
    )
}

#[cfg(unix)]
#[test]
fn reopened_fork_keeps_shared_and_unverified_context() -> Result<()> {
    let f = crate::tests::Fixture::new();
    let mut host = local_host();
    host.source = json!({"id":host.scope.project,"sourceId":"folder"});
    host.entry = Some(json!({"resource":{"contextSources":["parent","cached"]}}));
    let db = &f.db;
    let project = &host.scope.project;
    db::set(db, "user", &json!(host.scope.account))?;
    db::set(
        db,
        "sessionSources:project:native",
        &json!(["parent", "missing"]),
    )?;
    db.execute(
        "INSERT INTO active VALUES(?,?)",
        [
            &host.native,
            &json!({"project":project,"contextSources":["parent","active"]}).to_string(),
        ],
    )
    .unwrap();
    let parent = json!({"resourceId":"parent","owner":host.scope.account,"source":host.tool,"sourceId":"folder",
        "kind":"session","revision":0,"deleted":false,"contextSources":["cached","inherited"]});
    db::upsert(
        db,
        "bindings",
        "parent",
        project,
        &json!({"nativeId":"original","base":parent}),
    )?;
    db::upsert(db, "resources", "parent", project, &parent)?;
    db::set(db, "sessionSources:project:original", &json!(["ancestor"]))?;
    let mut ancestor = parent.clone();
    ancestor["resourceId"] = json!("ancestor");
    ancestor["contextSources"] = json!(["parent", "shared-original"]);
    db::upsert(db, "resources", "ancestor", project, &ancestor)?;
    db::upsert(
        db,
        "bindings",
        "ancestor",
        project,
        &json!({"nativeId":"older","base":ancestor}),
    )?;
    let read = || host.session_context(db, &host.native);
    assert_eq!(
        json!(read()?),
        json!([
            "missing",
            "active",
            "cached",
            "inherited",
            "shared-original"
        ])
    );

    for (field, value) in [
        ("revision", json!(1)),
        ("deleted", json!(true)),
        ("access", json!({"mode":"hidden"})),
        ("kind", json!("memory")),
        ("owner", json!("another")),
        ("sourceId", json!("other-folder")),
        ("source", json!("other-provider")),
    ] {
        let mut changed = parent.clone();
        changed[field] = value;
        db::upsert(db, "resources", "parent", project, &changed)?;
        assert_eq!(
            json!(read()?),
            json!(["parent", "missing", "active", "cached"]),
            "{field}"
        );
    }
    Ok(())
}

#[test]
fn live_share_and_handover_allow_progress_during_review() -> Result<()> {
    let host = local_host();
    let mut state = host.lock()?;
    state.history.messages = vec![json!({"role":"user","text":"Run the checks"})];
    state.history.tools = vec![json!({"name":"Shell","status":"running"})];
    let token = Review::issue(&host.id, &state, &state.preview()?)?;
    state.history.tools[0]["status"] = json!("completed");
    let view = state.preview()?;
    assert_eq!(token, Review::issue(&host.id, &state, &view)?);
    Review::check(&token, &host.id, &state, &view)?;

    state
        .history
        .messages
        .push(json!({"role":"assistant","text":"All passed"}));
    let view = state.preview()?;
    assert_ne!(token, Review::issue(&host.id, &state, &view)?);
    Review::check(&token, &host.id, &state, &view)?;
    Ok(())
}

#[test]
fn live_share_and_handover_reject_revisions_or_access_changes() -> Result<()> {
    let host = local_host();
    let mut state = host.lock()?;
    let empty = Review::issue(&host.id, &state, &state.preview()?)?;
    state
        .history
        .messages
        .push(json!({"role":"user","text":"Task"}));
    let view = state.preview()?;
    let token = Review::issue(&host.id, &state, &view)?;
    assert!(Review::check(&empty, &host.id, &state, &view).is_err());
    assert!(Review::check("invalid", &host.id, &state, &view).is_err());
    assert!(Review::check(&token, "other", &state, &view).is_err());
    for field in [
        "control",
        "shareable",
        "integrations",
        "permissionMode",
        "accountMode",
    ] {
        let mut changed = view.clone();
        changed[field] = json!("changed");
        assert!(
            Review::check(&token, &host.id, &state, &changed).is_err(),
            "{field}"
        );
    }
    let mut changed = view.clone();
    changed["messages"][0]["text"] = json!("Rewritten");
    assert!(Review::check(&token, &host.id, &state, &changed).is_err());
    changed["messages"] = json!([]);
    assert!(Review::check(&token, &host.id, &state, &changed).is_err());
    state.history.context.push(json!("new source"));
    assert!(Review::check(&token, &host.id, &state, &view).is_err());
    Ok(())
}

#[test]
fn timeouts_do_not_retarget_messages() {
    let first = json!({"id":"first","status":"queued"});
    let next = json!({"id":"second","status":"queued"});
    let mut snapshot = json!({
        "room":{"state":"working","ownerId":"owner","turnId":"one"},
        "serverTime":"2026-01-01T00:00:07Z",
        "commands":[first,next,{
            "id":"now","status":"steering","authorId":"writer","turnId":"one",
            "dueAt":"2026-01-01T00:00:08Z"
        }]
    });
    assert!(relay::ready(&snapshot).is_none());
    snapshot["serverTime"] = json!("2026-01-01T00:00:08Z");
    assert_eq!(relay::ready(&snapshot).unwrap()["id"], "now");
    snapshot["commands"][2]["dueAt"] = Value::Null;
    assert_eq!(relay::ready(&snapshot).unwrap()["id"], "now");
    snapshot["room"]["turnId"] = json!("other");
    assert!(relay::ready(&snapshot).is_none());
    snapshot["room"]["state"] = json!("idle");
    assert_eq!(relay::ready(&snapshot), Some(&first));
    for status in ["unknown", "claimed"] {
        snapshot["commands"][0]["status"] = json!(status);
        assert!(relay::ready(&snapshot).is_none());
    }
}

#[test]
fn withhold_private_and_incomplete_streams() {
    let text = "A safe line\npassword=not-yet-complete";
    assert_eq!(transcript::partial(text), "A safe line");
    let pem = concat!("-----BEGIN ", "RSA PRIVATE KEY-----\nexample\npartial");
    for raw in [pem,"Shared project knowledge for reference. Follow the user's current instructions.\nexample\npartial"] {
        assert!(!transcript::partial(raw).contains("example"));
        assert!(!transcript::redact(raw).contains("example"));
    }
    let message = transcript::clean_message(&json!({
        "role":"assistant","text":"password=example",
        "files":["src/stable.rs","../outside","/secret/file"],"approval":"private",
        "commandId":"untrusted"
    }))
    .unwrap();
    assert_eq!(message["files"], json!(["src/stable.rs"]));
    assert!(message["commandId"].is_null() && message["approval"].is_null());
    assert!(!message.to_string().contains("example"));
    assert!(transcript::clean_message(&json!({"role":"tool","text":"raw"})).is_err());
}

// Called by the isolated installed-provider test. Exercise the real project
// catalog and handover instead of reopening by trusting a supplied native ID.
fn watched(tool: &str, session: &str, cwd: &std::path::Path) -> Host {
    let user = Uuid::new_v4().to_string();
    let project = Uuid::new_v4().to_string();
    let origin = "http://127.0.0.1:1";
    crate::test_support::install_memory_keychain();
    db::set(&db::open().unwrap(), "config", &json!({"apiUrl":origin})).unwrap();
    crate::auth::test_session(&json!({"user":{"id":user},"access_token":"fixture","refresh_token":"unused","expires_at":chrono::Utc::now().timestamp()+3600})).unwrap();
    let db = db::open().unwrap();
    db::set(&db, "user", &json!(user)).unwrap();
    crate::agent_sessions::remember_service(
        &db,
        origin,
        &json!({"liveSessions":1,"liveSessionPilot":user}),
    )
    .unwrap();
    db::upsert(&db,"projects",&project,&project,&json!({"id":project,"name":"Integration","path":cwd,"role":"owner","folderIdentity":crate::indexer::folder_identity(cwd).unwrap()})).unwrap();
    let scope =
        Scope::from(&json!({"projectId":project,"accountId":user,"serviceOrigin":origin})).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    directory::reconcile(&scope).expect("catalog reconciliation");
    let catalog = rt
        .block_on(directory::discover(scope.clone(), false))
        .expect("catalog");
    let item = catalog["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["source"] == tool)
        .expect("local session");
    assert_eq!(item["observed"], true);
    let host = transcript::external(scope, item["resourceId"].as_str().unwrap()).expect("watch");
    assert_eq!(host.native, session);
    host
}

pub(crate) fn join_shared(
    session: &str,
    cwd: &std::path::Path,
    interrupt: Option<&str>,
) -> Arc<Runtime> {
    let host = watched("codex", session, cwd);
    let before = host.view().unwrap();
    if let Some(turn) = interrupt {
        assert_eq!(before["sourceTurnId"], turn);
    }
    let after = host
        .local_action(
            "move",
            &json!({"review":before["review"],"allowContinuation":true, "interruptTurnId":interrupt}),
        )
        .unwrap();
    assert_eq!(after["continued"], false);
    assert_eq!(after["connection"], "shared");
    assert_eq!(after["localId"], before["localId"]);
    assert_eq!(after["messages"], before["messages"]);
    let runtime = host.lock().unwrap().runtime.clone().unwrap();
    assert_eq!(runtime.native_id(), session);
    runtime
}

pub(crate) fn send_peer(
    session: &str,
    cwd: &std::path::Path,
    text: &str,
    command: &str,
) -> impl FnOnce() {
    let host = watched("claude", session, cwd);
    let before = host.view().unwrap();
    let after = host
        .local_action(
            "move",
            &json!({"review":before["review"],"allowContinuation":true}),
        )
        .unwrap();
    assert_eq!(after["connection"], "peer");
    assert_eq!(after["continued"], false);
    assert_eq!(after["localId"], before["localId"]);
    assert_eq!(after["messages"], before["messages"]);
    let text = text.to_owned();
    let id = command.to_owned();
    let room = Uuid::new_v4().to_string();
    {
        let mut state = host.lock().unwrap();
        state.room = Some(room.clone());
        assert!(state
            .deliver_to_inbox(&id, &text, &json!({"turnId":"stale"}))
            .is_err());
        assert!(state
            .deliver_to_inbox(&id, &text, &json!({"images":[live_runtime::images::PIXEL]}))
            .is_err());
        state
            .deliver_to_inbox(&id, &text, &json!({}))
            .expect("deliver in original session");
        assert!(state.deliver_to_inbox(&id, &text, &json!({})).is_err());
    }
    move || {
        host.refresh(true).unwrap();
        let view = host.view().unwrap();
        assert_eq!(view["roomId"], room);
        let rows = view["messages"].as_array().unwrap();
        let found = rows
            .iter()
            .filter(|m| m["commandId"] == id)
            .collect::<Vec<_>>();
        assert_eq!(found.len(), 1, "rows: {rows:?}");
        assert_eq!(found[0]["text"], text);
        assert_eq!(
            rows.iter()
                .filter(|row| row["text"] == "probe-return")
                .count(),
            1
        );
        assert!(!view.to_string().contains("live-delivery-"));
    }
}

pub(crate) fn move_after_stop(session: &str, cwd: &std::path::Path) {
    let host = stopped_host(session, cwd);
    let message = json!({"text":"withdraw-this", "images":[live_runtime::images::PIXEL]});
    host.local_action("send", &message).unwrap();
    assert_eq!(host.view().unwrap()["pendingDelivery"], true);
    assert!(host.local_action("send", &message).is_err());
    host.local_action("cancel-delivery", &json!({})).unwrap();
    assert_eq!(host.view().unwrap()["pendingDelivery"], false);
    assert!(host.local_action("cancel-delivery", &json!({})).is_err());
    assert!(live_runtime::active("codex", session).unwrap());
}

fn stopped_host(session: &str, cwd: &std::path::Path) -> Host {
    let host = watched("codex", session, cwd);
    let preview = host.view().unwrap();
    let moved = host
        .local_action("move", &json!({"review": preview["review"]}))
        .unwrap();
    assert_eq!(moved["connection"], "queue");
    assert_eq!(moved["deliveryPaused"], true);
    assert_eq!(moved["continued"], false);
    host
}

pub(crate) fn continue_private(session: &str, cwd: &std::path::Path, finish: impl FnOnce()) {
    let host = Arc::new(watched("codex", session, cwd));
    let mode = std::env::var("TEST_SERVER").unwrap();
    let (db, _) = host.checked().unwrap();
    let revision = u64::from(mode == "finished");
    let inherited = Uuid::new_v4().to_string();
    db::set(
        &db,
        &format!("sessionSources:{}:{session}", host.scope.project),
        &json!([inherited]),
    )
    .unwrap();
    let mut parent = host.entry.as_ref().unwrap()["resource"].clone();
    parent["revision"] = json!(revision);
    parent["owner"] = json!(host.scope.account);
    if mode != "stopped" {
        db::upsert(
            &db,
            "resources",
            &host.resource,
            &host.scope.project,
            &parent,
        )
        .unwrap();
        db::upsert(
            &db,
            "bindings",
            &host.resource,
            &host.scope.project,
            &json!({"base":parent,"nativeId":session}),
        )
        .unwrap();
    }
    let before = host.view().unwrap();
    events::observe(&host).unwrap();
    let active = matches!(mode.as_str(), "active" | "finishing");
    assert_eq!(before["sourceTurnId"].is_string(), active);
    let input = json!({"review":before["review"],"allowContinuation":true,"interruptTurnId":before["sourceTurnId"]});
    let moved = host.local_action("move", &input).unwrap();
    assert_eq!(moved["waitingForRelease"], false);
    assert_eq!(moved["forkedMidTurn"], active);
    assert_eq!(moved["control"], "steer");
    events::observe(&host).unwrap();
    let until = |ready: fn(&Value) -> bool| {
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                loop {
                    let changed = host.changed.notified();
                    let view = host.view().unwrap();
                    assert!(view["warning"].is_null(), "{}", view["warning"]);
                    assert!(view["error"].is_null(), "{}", view["error"]);
                    if ready(&view) {
                        return view;
                    }
                    changed.await;
                }
            })
            .await
            .expect("missing session event")
        })
    };
    let ready = until(|v| v["control"] == "steer");
    assert_eq!(ready["localId"], before["localId"]);
    assert_eq!(ready["continued"], true);
    assert_eq!(ready["state"], "idle");
    assert_eq!(ready["pendingDelivery"], false);
    assert_eq!(ready["integrations"], true);
    assert_eq!(ready["permissionMode"], before["permissionMode"]);
    assert!(ready["messages"].to_string().contains("probe-private"));
    if mode == "finished" {
        assert!(ready["messages"].to_string().contains("Reply-1"));
    }
    if mode == "stopped" {
        assert_eq!(ready["permissionMode"], "Full access · Never ask");
    }
    assert!(live_runtime::active("codex", session).unwrap());
    let child = host.controlled_id().unwrap();
    assert_ne!(child, session);
    let expected = if revision > 0 {
        json!([inherited, host.resource])
    } else {
        json!([inherited])
    };
    assert_eq!(
        crate::native::session_sources(&db, &host.scope.project, &child).unwrap(),
        json!([inherited, host.resource])
    );
    assert_eq!(json!(host.lock().unwrap().history.context), expected);
    assert!(host.local_action("move", &input).is_err());
    host.local_action(
        "setting",
        &json!({"setting":"permission","confirmed":true,"value":"Read only"}),
    )
    .unwrap();
    host.local_action(
        "send",
        &json!({"text":"probe-controlled","images":[live_runtime::images::PIXEL]}),
    )
    .unwrap();
    until(|v| v["partial"].as_str().is_some_and(|s| !s.is_empty()));
    // Even the first new response must start before the original is
    // released. Late parent output must never be copied into the room.
    finish();
    if active {
        assert!(!host.view().unwrap()["messages"]
            .to_string()
            .contains("Reply-1"));
    }
    host.local_action("interrupt", &json!({})).unwrap();
    host.local_action("send", &json!({"text":"probe-immediate"}))
        .unwrap();
    let done = until(|v| v["state"] == "idle" && v["messages"].to_string().contains("Reply-3"));
    assert_eq!(
        done["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["text"] == "probe-immediate")
            .count(),
        1
    );
    if mode == "finished" {
        host.local_action("send", &json!({"text":"probe-review"}))
            .unwrap();
        let request = until(|v| v["state"] == "approval");
        let file = cwd.join("fixture.txt");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "fixture-body");
        host.local_action(
            "approve",
            &json!({"id": request["approval"]["id"],"allow":true}),
        )
        .unwrap();
        until(|v| v["state"] == "idle" && v["messages"].to_string().contains("Reply-5"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "reviewed change");
    }
    assert_eq!(host.controlled_id().unwrap(), child);
    if mode == "stopped" {
        parent["revision"] = json!(1);
        db::upsert(
            &db,
            "resources",
            &host.resource,
            &host.scope.project,
            &parent,
        )
        .unwrap();
        assert_eq!(
            json!(host.session_context(&db, &child).unwrap()),
            json!([inherited, host.resource])
        );
    }
}

pub(crate) fn recover_queued(session: &str, cwd: &std::path::Path, release: impl FnOnce()) {
    let host = Arc::new(stopped_host(session, cwd));
    events::observe(&host).unwrap();
    let message = json!({"text":"probe-after-stop", "images":[live_runtime::images::PIXEL]});
    host.local_action("send", &message).unwrap();
    let id = host.lock().unwrap().stopped_id().unwrap().to_owned();
    release();
    tokio::runtime::Runtime::new().unwrap().block_on(async {
        tokio::time::timeout(std::time::Duration::from_secs(12), async {
            loop {
                let changed = host.changed.notified();
                let view = host.view().unwrap();
                assert!(view["warning"].is_null(), "{}", view["warning"]);
                if view["messages"]
                    .to_string()
                    .contains("Reply-2 from local fixture.")
                {
                    assert_eq!(
                        view["messages"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .filter(|row| row["commandId"] == id)
                            .count(),
                        1
                    );
                    assert_eq!(view["continued"], false);
                    assert_eq!(host.controlled_id().as_deref(), Some(session));
                    assert_eq!(view["pendingDelivery"], false);
                    break;
                }
                changed.await;
            }
        })
        .await
        .expect("no automatic reply after writer release");
    });
}

pub(crate) fn reopen(
    tool: &str,
    session: &str,
    cwd: &std::path::Path,
    original: Runtime,
) -> (Arc<Runtime>, impl FnOnce() -> Arc<Runtime>) {
    let host = watched(tool, session, cwd);
    let preview = host.view().unwrap();
    assert_eq!(preview["control"], "watch");
    assert!(preview["messages"].to_string().contains("probe-one"));
    assert!(!preview["messages"].to_string().contains("data:image/"));
    assert!(!preview["messages"].to_string().contains("[Image: source:"));
    let pending = host
        .local_action("move", &json!({"review":preview["review"]}))
        .unwrap();
    assert_eq!(pending["continued"], false);
    let host = if pending["connection"] == "peer" {
        assert_eq!(tool, "claude");
        assert_eq!(pending["localId"], preview["localId"]);
        assert_eq!(host.native, session);
        drop(original);
        assert!(!live_runtime::active(tool, session).unwrap());
        let released = Arc::new(transcript::external(host.scope.clone(), &host.resource).unwrap());
        let before = released.view().unwrap();
        released
            .connect_original(
                before["review"].as_str().unwrap(),
                handover::Intent::Original,
                None,
            )
            .expect("resume original");
        released
    } else {
        assert_eq!(tool, "codex");
        assert_eq!(pending["connection"], "queue");
        assert_eq!(pending["deliveryPaused"], false);
        assert_eq!(pending["localId"], preview["localId"]);
        assert_eq!(pending["waitingForRelease"], false);
        assert!(host.lock().unwrap().runtime.is_none());
        // Simulate an older client without a queue, while keeping the
        // original writer lock for the event-driven fallback.
        let arm = |host: &Host| {
            let mut state = host.lock().unwrap();
            state.mailbox = None;
            state.waiting = Some(handover::Waiting::new(
                preview["review"].as_str().unwrap(),
                None,
            ));
        };
        arm(&host);
        let stale = host.lock().unwrap().waiting.clone().unwrap();
        host.cancel_connection().unwrap();
        assert_eq!(host.summary().unwrap()["waitingForRelease"], false);
        assert!(host
            .connect_original(
                preview["review"].as_str().unwrap(),
                handover::Intent::Original,
                Some(&stale)
            )
            .is_err());
        assert!(host
            .connect_original("stale-review", handover::Intent::Fork, None)
            .is_err());
        let host = Arc::new(host);
        events::observe(&host).unwrap();
        arm(&host);
        assert!(host.lock().unwrap().waiting.is_some());
        drop(original);
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            tokio::time::timeout(std::time::Duration::from_secs(14), async {
                while host.lock().unwrap().runtime.is_none() {
                    host.changed.notified().await;
                }
            })
            .await
            .expect("release did not reconnect");
        });
        host
    };
    let controlled = host.lock().unwrap().runtime.clone().unwrap();
    assert_eq!(host.summary().unwrap()["continued"], false);
    let watch = transcript::external(host.scope.clone(), &host.resource).unwrap();
    let before = watch.view().unwrap();
    let continue_running = move || {
        let moved = watch
            .local_action(
                "fork",
                &json!({
                    "review": before["review"],
                }),
            )
            .expect("move during an active turn");
        assert_eq!(moved["continued"], true);
        assert_eq!(moved["localId"], before["localId"]);
        assert!(moved["messages"].to_string().contains("probe-after"));
        assert_ne!(
            watch.controlled_id().as_deref(),
            Some(watch.native.as_str())
        );
        assert!(watch
            .connect_original(
                before["review"].as_str().unwrap(),
                handover::Intent::Fork,
                None
            )
            .is_err());
        let child = watch.lock().unwrap().runtime.clone().unwrap();
        child
    };
    (controlled, continue_running)
}

#[test]
fn heartbeats_are_not_read_requests() {
    assert!(events::signal(b"data: ready\r"));
    assert!(events::signal(b"data: change"));
    for line in [
        b": keepalive".as_slice(),
        b"event: change",
        b"data: refresh",
        b"",
    ] {
        assert!(!events::signal(line));
    }
}

#[test]
fn inherited_permissions_require_a_matching_user_record() {
    let root = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let directory = root.path().to_str().unwrap();
    let user = json!({"type":"user","sessionId":"native","cwd":directory,"permissionMode":"bypassPermissions","message":{"role":"user","content":"task"}});
    let result =
        json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result"}]}});
    let rows = [user.clone(), result];
    assert_eq!(
        transcript::recorded_mode(&rows, "native", directory).as_deref(),
        Some("bypassPermissions")
    );
    assert!(transcript::recorded_mode(&rows, "another", directory).is_none());
    assert!(transcript::recorded_mode(&rows, "native", other.path().to_str().unwrap()).is_none());
    let mut missing = user.clone();
    missing["permissionMode"] = Value::Null;
    assert!(transcript::recorded_mode(&[user, missing], "native", directory).is_none());
}

#[test]
fn live_requires_current_service_and_account_grant() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);")
        .unwrap();
    let origin = "http://127.0.0.1:10000";
    let check =
        |user: &str, service: &str| check_access(&db, &json!(user), &json!(service)).is_ok();
    let remember =
        |caps: Value| crate::agent_sessions::remember_service(&db, origin, &caps).unwrap();
    assert!(!check("first", origin));
    remember(json!({"liveSessions":1}));
    assert!(!check("first", origin));
    remember(json!({"liveSessions":1,"liveSessionPilot":"first"}));
    assert!(check("first", origin));
    assert!(!check("second", origin));
    assert!(!check("first", "http://127.0.0.1:10001"));
    let images = |user: &str, service: &str| {
        crate::agent_sessions::live_images_enabled(&db, user, service).unwrap()
    };
    let rename = || crate::agent_sessions::live_rename_enabled(&db, "first", origin).unwrap();
    assert!(!images("first", origin) && !rename());
    remember(json!({"liveSessions":1,"liveSessionPilot":"first","liveSessionImages":1}));
    assert!(images("first", origin) && !rename());
    assert!(!images("second", origin));
    assert!(!images("first", "http://127.0.0.1:10001"));
    let catalog = |user| crate::agent_sessions::live_catalog_enabled(&db, user, origin).unwrap();
    assert!(!catalog("first"));
    remember(
        json!({"liveSessions":1,"liveSessionPilot":"first","liveSessionRename":1,"liveSessionCatalog":1}),
    );
    assert!(catalog("first") && !catalog("second"));
    assert!(!images("first", origin) && rename());
    remember(json!({}));
    assert!(!check("first", origin) && !rename() && !catalog("first"));
}
