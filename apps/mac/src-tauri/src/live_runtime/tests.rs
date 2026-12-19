use super::*;

fn session(protocol: Protocol) -> Session {
    let mut session = Session::new(protocol, PathBuf::new(), Some("example"));
    session.turn = Some("active".into());
    session
}

#[test]
fn rejects_untrusted_identifiers() {
    assert!(valid_id("../outside").is_err());
    assert!(valid_id("00000000-0000-0000-0000-000000000000").is_err());
    assert!(valid_id(&Uuid::new_v4().to_string()).is_ok());
    assert!(protocol("unknown").is_err());
    assert!(
        Runtime::open_with_mode("claude", None, Path::new("."), Some("bypassPermissions")).is_err()
    );
    assert!(Runtime::continue_from("codex", "../outside", Path::new("."), None).is_err());
}

#[test]
fn continuation_only_inherits_the_current_native_sandbox_in_the_same_checkout() {
    let root = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let cwd = root.path();
    let id = Uuid::new_v4().to_string();
    let mut rows = vec![
        json!({"type":"session_meta","payload":{"id":id}}),
        json!({"type":"turn_context","payload":{
            "cwd":cwd, "sandbox_policy":{"type":"workspace-write"},
            "approval_policy":"on-request","approvals_reviewer":"user",
            "permission_profile":{"type":"managed"}
        }}),
        json!({"type":"response_item","payload":{
            "cwd":cwd,"sandbox_policy":{"type":"danger-full-access"}
        }}),
    ];
    assert_eq!(
        recorded_sandbox(&rows, &id, cwd)
            .as_ref()
            .map(InheritedMode::label),
        Some("Default · Ask when needed")
    );
    assert!(recorded_sandbox(&rows, "wrong", cwd).is_none());
    assert!(recorded_sandbox(&rows, &id, other.path()).is_none());
    rows[1]["payload"]["sandbox_policy"]["type"] = json!("danger-full-access");
    assert!(recorded_sandbox(&rows, &id, cwd).is_none());
    rows[1]["payload"]["permission_profile"]["type"] = json!("disabled");
    assert_eq!(
        recorded_sandbox(&rows, &id, cwd)
            .as_ref()
            .map(InheritedMode::label),
        Some("Full access · Ask when needed")
    );
    rows.push(json!({"type":"event_msg","payload":{
        "type":"thread_settings_applied", "thread_id":id,
        "thread_settings":{"cwd":cwd,"permission_profile":{"type":"managed"}}
    }}));
    assert!(recorded_sandbox(&rows, &id, cwd).is_none());
}

#[test]
fn reports_native_login_without_identity_or_credentials() {
    for (kind, label) in [
        ("apiKey", "API key"),
        ("chatgpt", "Subscription"),
        ("amazonBedrock", "Managed"),
    ] {
        let auth = json!({"account":{"type":kind,"email":"private"}});
        assert_eq!(app_server::account_mode(&auth), label);
    }
    assert_eq!(
        app_server::account_mode(&json!({"requiresOpenaiAuth":false})),
        "Local"
    );
    assert_eq!(
        stream::account_mode(&json!({"apiKeySource":"ANTHROPIC_API_KEY","tokenSource":"none"})),
        "API key"
    );
    assert_eq!(
        stream::account_mode(&json!({"tokenSource":"claude.ai","apiKeySource":"none"})),
        "Subscription"
    );
    assert_eq!(
        stream::account_mode(&json!({"apiProvider":"firstParty","subscriptionType":"paid"})),
        "Subscription"
    );
    assert_eq!(stream::account_mode(&Value::Null), "Unknown");
}

#[test]
fn records_only_matching_input_and_visible_messages() {
    let mut s = session(Protocol::Server);
    s.pending = Some(Pending {
        id: "expected".into(),
        text: "hello".into(),
        images: Images::default(),
    });
    let event = |id: &str, role: &str| {
        json!({
            "method":"item/completed", "params":{"threadId":"example","turnId":"active",
                "item":{"type":role,"clientId":id,"content":[{"type":"text","text":"hello"}],"text":"token=private"}}
        })
    };
    assert!(app_server::event(&mut s, &event("wrong", "userMessage")).is_err());
    app_server::event(&mut s, &event("expected", "userMessage")).unwrap();
    app_server::event(&mut s, &event("a", "reasoning")).unwrap();
    app_server::event(&mut s, &event("b", "commandExecution")).unwrap();
    app_server::event(&mut s, &event("c", "agentMessage")).unwrap();
    assert!(s.pending.is_none());
    assert_eq!(s.messages.len(), 2);
    assert_eq!(s.messages[0]["commandId"], "expected");
    assert!(!s.snapshot().to_string().contains("private"));
}

#[test]
fn routes_only_one_shot_approval_and_rejects_unrelated_turns() {
    let mut s = session(Protocol::Server);
    let mut v = json!({"id":0,"method":"item/commandExecution/requestApproval",
        "params":{"threadId":"example","turnId":"unrelated","command":"echo sample",
        "cwd":"/tmp","proposedExecpolicyAmendment":["echo"],"availableDecisions":["accept","cancel"]}});
    let reply = app_server::event(&mut s, &v).unwrap().unwrap();
    assert_eq!(reply["id"], 0);
    assert!(reply["error"].is_object());
    v["params"]["turnId"] = json!("active");
    assert!(app_server::event(&mut s, &v).unwrap().is_none());
    assert_eq!(s.snapshot()["state"], "approval");
    assert_eq!(
        s.approvals.pop_front().unwrap().answer(true),
        json!({"id":0,"result":{"decision":"accept"}})
    );
    app_server::event(&mut s, &v).unwrap();
    assert_eq!(
        s.approvals.pop_front().unwrap().answer(false)["result"]["decision"],
        "cancel"
    );
    v["method"] = json!("item/permissions/requestApproval");
    assert_eq!(
        app_server::event(&mut s, &v).unwrap().unwrap()["result"]["permissions"],
        json!({})
    );
}

#[test]
fn shows_the_exact_native_patch_without_exposing_it_in_messages() {
    let mut s = session(Protocol::Server);
    let patch = json!({"id":"file","type":"fileChange","changes":[{"path":"test.rs","diff":"private edit"}]});
    app_server::event(&mut s,&json!({"method":"item/started","params":{"threadId":"example","turnId":"active","item":patch}})).unwrap();
    assert_eq!(s.activity, "Editing files");
    let request = json!({"id":4,"method":"item/fileChange/requestApproval",
        "params":{"threadId":"example","turnId":"active","itemId":"file"}});
    app_server::event(&mut s, &request).unwrap();
    assert!(s.snapshot()["approval"]["description"]
        .as_str()
        .unwrap()
        .contains("private edit"));
    assert!(s.messages.is_empty());
    let changed = json!({"method":"item/fileChange/patchUpdated","params":{
        "threadId":"example","turnId":"active","itemId":"file",
        "changes":[{"path":"test.rs","diff":"a different edit"}]
    }});
    assert!(app_server::event(&mut s, &changed).is_err());
    app_server::event(
        &mut s,
        &json!({"method":"serverRequest/resolved","params":{"threadId":"example","requestId":4}}),
    )
    .unwrap();
    assert!(s.approvals.is_empty());
}

#[test]
fn refuses_changed_mode_and_filters_private_outputs() {
    let mut s = session(Protocol::Stream);
    s.policy = json!("default");
    let input =
        json!({"type":"user","message":{"content":[{"type":"tool_result","content":"private"}]}});
    let reply = json!({"type":"assistant","message":{"content":[
        {"type":"thinking","text":"private"}, {"type":"text","text":"public"},
        {"type":"tool_use","name":"Edit","text":"private"}
    ]}});
    stream::event(&mut s, &input).unwrap();
    stream::event(&mut s, &reply).unwrap();
    assert_eq!(s.activity, "Editing a file");
    assert_eq!(s.messages.len(), 1);
    assert_eq!(s.messages[0]["text"], "public");
    assert!(!s.snapshot().to_string().contains("private"));
    assert!(stream::event(&mut s, &json!({"type":"result","session_id":"wrong"})).is_err());
    assert!(stream::event(
        &mut s,
        &json!({"type":"system","subtype":"status","permissionMode":"bypassPermissions"})
    )
    .is_err());
    let mut s = session(Protocol::Server);
    s.auth = "original".into();
    s.account_mode = "Subscription";
    let event = json!({"method":"account/updated","params":{"authMode":"apikey"}});
    assert!(app_server::event(&mut s, &event).is_err());
    let event = json!({"method":"thread/settings/updated","params":{"threadId":"example",
        "threadSettings":{"sandboxPolicy":{"type":"dangerFullAccess"}}}});
    assert!(app_server::event(&mut s, &event).is_err());
}

#[test]
fn streaming_approval_cannot_install_new_rules() {
    let mut s = session(Protocol::Stream);
    let input = json!({"file_path":"fixture.txt","new_string":"hello"});
    let request = json!({"type":"control_request","request_id":"abc","request":{
        "subtype":"can_use_tool","input":input,"tool_name":"Edit",
        "permission_suggestions":[{"type":"setMode","mode":"acceptEdits"}]}});
    stream::event(&mut s, &request).unwrap();
    let response = s.approvals.pop_front().unwrap().answer(true);
    assert_eq!(
        response["response"]["response"],
        json!({"behavior":"allow","updatedInput":input})
    );
    stream::event(&mut s, &request).unwrap();
    stream::event(
        &mut s,
        &json!({"type":"control_cancel_request","request_id":"abc"}),
    )
    .unwrap();
    assert!(s.approvals.is_empty());
}

#[test]
fn only_relative_file_references_are_visible() {
    let mut s = session(Protocol::Server);
    s.root = PathBuf::from("/workspace");
    for path in [
        "/workspace/src/main.rs",
        "src/main.rs",
        "/other/private.txt",
        ".env",
        "../outside.rs",
        ".git/config",
    ] {
        s.note_file(&json!(path));
    }
    s.assistant("done");
    assert_eq!(s.messages[0]["files"], json!(["src/main.rs"]));
}

#[cfg(unix)]
#[tokio::test]
async fn stdout_and_disconnect_wake_the_host_without_polling() {
    use std::process::{Command, Stdio};
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", r#"read -r _; echo '{"update":1}'; read -r _"#])
        .stdout(Stdio::piped());
    let pipe = Pipe::start(&mut cmd).unwrap();
    let mut changes = pipe.updates.clone();
    pipe.write(json!("next")).unwrap();
    tokio::time::timeout(TIMEOUT, changes.changed())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pipe.try_receive().unwrap(), Some(json!({"update":1})));
    pipe.write(json!("exit")).unwrap();
    tokio::time::timeout(TIMEOUT, changes.changed())
        .await
        .unwrap()
        .unwrap();
    assert!(pipe.try_receive().is_err());
}

#[test]
#[ignore = "run scripts/live-session-probe/adapters.mjs with both installed CLIs"]
fn exercise_local_adapters() {
    let cwd = std::env::current_dir().unwrap();
    assert!(std::env::var("ANTHROPIC_API_KEY").is_ok_and(|key| key == "local-fixture"));
    assert!(std::env::var("ANTHROPIC_BASE_URL")
        .unwrap()
        .starts_with("http://127.0.0.1:"));
    let temporary = Path::new("/tmp").canonicalize().unwrap();
    let test_root = cwd.parent().unwrap();
    assert_eq!(test_root.parent(), Some(temporary.as_path()));
    assert!(test_root
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("room-"));
    assert_eq!(crate::db::home().unwrap(), test_root.join("home"));
    assert!(crate::native::codex_home()
        .unwrap()
        .starts_with(crate::db::home().unwrap()));
    assert!(crate::native::claude_home()
        .unwrap()
        .starts_with(crate::db::home().unwrap()));
    let tool = std::env::var("TEST_PROVIDER").unwrap();
    let bypass = std::env::var("TEST_ACCESS").unwrap() == "full";
    let observer = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let wait = |r: &Runtime, condition: fn(&Value) -> bool| {
        let mut changes = r.changes();
        observer.block_on(async {
            tokio::time::timeout(TIMEOUT, async {
                loop {
                    let v = r.snapshot();
                    if condition(&v) {
                        return v;
                    }
                    assert!(v["state"] != "offline", "local runtime disconnected");
                    changes.changed().await.unwrap();
                }
            })
            .await
            .expect("native output")
        })
    };
    if !bypass {
        let home = if tool == "claude" {
            crate::native::claude_home().unwrap()
        } else {
            crate::native::codex_home().unwrap()
        };
        let skill = home.join("skills/room-test");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(
            skill.join("SKILL.md"),
            "---\nname: room-test\ndescription: Sample skill\n---\nFixture instructions.",
        )
        .unwrap();
        let runtime = Runtime::start(&tool, None, &cwd, None, true).unwrap();
        assert!(runtime.catalog_entries(test_root).is_err());
        for present in [true, false] {
            if !present {
                std::fs::remove_file(skill.join("SKILL.md")).unwrap();
            }
            let mut changes = runtime.changes();
            runtime.refresh_catalog().unwrap();
            observer.block_on(async {
                tokio::time::timeout(TIMEOUT, async {
                    loop {
                        runtime.drain().unwrap();
                        let (skills, _) = runtime.catalog_entries(&cwd).unwrap();
                        if skills
                            .iter()
                            .any(|s| s["name"] == "room-test" && s["description"] == "Sample skill")
                            == present
                        {
                            break;
                        }
                        changes.changed().await.unwrap();
                    }
                })
                .await
                .expect("live skills should follow the provider");
            });
        }
    }
    let r = Runtime::open(&tool, None, &cwd).expect("opening");
    let session = r.native_id().to_owned();
    assert!(active(&tool, &session).unwrap());
    assert!(Runtime::open(&tool, Some(&session), &cwd).is_err());
    assert!(r.shareable());
    let permission = r.snapshot()["permissionMode"].clone();
    assert_eq!(
        permission,
        match (tool.as_str(), bypass) {
            ("claude", true) => "Bypass permissions",
            ("claude", false) => "Default",
            (_, true) => "Full access · Never ask",
            (_, false) => "Read only · Ask when needed",
        }
    );
    assert_eq!(
        r.snapshot()["accountMode"],
        if tool == "claude" { "API key" } else { "Local" }
    );
    let first = r.snapshot();
    let options = r.options("model").expect("load native models");
    if tool == "claude" {
        let selected = options["models"]
            .as_array()
            .unwrap()
            .iter()
            .find(|model| model["id"] == first["model"])
            .expect("initial selection matches a provider model");
        assert_eq!(first["modelName"], selected["name"]);
        assert!(first["modelName"]
            .as_str()
            .unwrap()
            .chars()
            .any(|c| c.is_ascii_digit()));
        assert!(selected["efforts"]
            .as_array()
            .unwrap()
            .contains(&first["effort"]));
    }
    assert!(!options["models"].as_array().unwrap().is_empty());
    assert_eq!(options["connectors"], json!([]));
    let model = options["models"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|m| m["efforts"].as_array().unwrap().iter().any(|e| e == "high"))
        .expect("one supported reasoning model");
    let label = &model["name"];
    let model = &model["id"];
    r.configure(&json!({"setting":"model","value":model}))
        .expect("choose a supported model");
    assert_eq!(&r.snapshot()["model"], model);
    assert_eq!(&r.snapshot()["modelName"], label);
    r.configure(&json!({"setting":"effort","value":"high"}))
        .expect("select supported reasoning");
    assert_eq!(r.snapshot()["effort"], "high");
    if !bypass {
        let value = if tool == "claude" {
            "Accept edits"
        } else {
            "Default"
        };
        assert!(r
            .configure(&json!({"setting":"permission","value":value}))
            .is_err());
        r.configure(&json!({"setting":"permission","value":value,"confirmed":true}))
            .expect("switch permissions");
        let full = if tool == "claude" {
            "Bypass permissions"
        } else {
            "Full access"
        };
        r.configure(&json!({"setting":"permission","value":full,"confirmed":true}))
            .expect("explicit full access");
        assert!(r.snapshot()["permissionMode"]
            .as_str()
            .unwrap()
            .starts_with(full));
        r.configure(&json!({"setting":"permission","value":if tool=="claude"{"Default"}else{"Read only"},"confirmed":true})).expect("restore permissions");
    }
    let id = || Uuid::new_v4().to_string();
    let attachments = Images::parse(&json!({"images":[images::PIXEL]})).unwrap();
    r.send_with_images("probe-one", &id(), None, &attachments)
        .expect("start");
    let view = wait(&r, |v| v["partial"].is_string() && v["partial"] != "");
    assert!(r.send("probe-stale", &id(), Some("stale")).is_err());
    let multiple = Images::parse(&json!({"images":[images::PIXEL,images::PIXEL]})).unwrap();
    r.send_with_images("probe-two", &id(), view["turnId"].as_str(), &multiple)
        .expect("steer");
    let final_view = wait(&r, |v| v["state"] == "idle");
    assert!(final_view["messages"].to_string().contains("Reply-2"));
    assert!(!final_view.to_string().contains("data:image/"));
    let mut local = final_view.clone();
    r.include_previews(&mut local).unwrap();
    assert_eq!(
        local["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["images"][0] == images::PIXEL)
            .count(),
        2
    );
    assert_eq!(
        final_view["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| v["role"] == "user")
            .count(),
        2
    );
    r.send("probe-interrupt", &id(), None)
        .expect("interrupt input");
    wait(&r, |v| v["partial"].is_string() && v["partial"] != "");
    r.interrupt().unwrap();
    wait(&r, |v| v["state"] == "idle");
    if tool == "codex" {
        crate::live::tests::move_after_stop(&session, &cwd);
    }
    r.send("probe-tool", &id(), None).expect("tool input");
    if !bypass {
        let review = wait(&r, |v| v["state"] == "approval");
        assert!(review["approval"]["description"]
            .as_str()
            .unwrap()
            .contains("fixture.txt"));
        assert!(r.approve("invalid", true).is_err());
        assert_eq!(
            std::fs::read_to_string(cwd.join("fixture.txt")).unwrap(),
            "fixture-body"
        );
        r.approve(review["approval"]["id"].as_str().unwrap(), true)
            .expect("allow once");
    }
    let last = wait(&r, |v| v["state"] == "idle");
    assert_eq!(
        std::fs::read_to_string(cwd.join("fixture.txt")).unwrap(),
        "reviewed change"
    );
    assert!(last["messages"].to_string().contains("fixture.txt"));
    assert!(!last["messages"].to_string().contains("fixture-body"));
    assert!(last["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t["status"] == "completed"));
    // A one-off session setting must survive a different user default.
    if bypass && tool == "codex" {
        let config = crate::native::codex_home().unwrap().join("config.toml");
        let settings = std::fs::read_to_string(&config)
            .unwrap()
            .replace("danger-full-access", "read-only")
            .replace("never", "on-request");
        std::fs::write(config, settings).unwrap();
    }
    if bypass && tool == "claude" {
        std::fs::write(
            crate::native::claude_home().unwrap().join("settings.json"),
            "{}",
        )
        .unwrap();
    }
    let (r, continue_running) = crate::live::tests::reopen(&tool, &session, &cwd, r);
    assert_eq!(r.native_id(), session);
    assert_eq!(r.snapshot()["permissionMode"], permission);
    r.send("probe-after", &id(), None).expect("resumed input");
    let last = wait(&r, |v| v["state"] == "idle");
    assert_eq!(last["messages"].as_array().unwrap().len(), 2);

    // Keep the original request open until the fork's first request reaches
    // loopback inference. Both writers must then accept independent prompts.
    r.send("probe-running", &id(), None).expect("parent input");
    let running = wait(&r, |v| v["partial"].as_str().is_some_and(|s| !s.is_empty()));
    if !bypass {
        if tool == "claude" {
            std::fs::write(
                crate::native::claude_home().unwrap().join("settings.json"),
                r#"{"permissions":{"defaultMode":"bypassPermissions"}}"#,
            )
            .unwrap();
        } else {
            let config = crate::native::codex_home().unwrap().join("config.toml");
            let changed = std::fs::read_to_string(&config)
                .unwrap()
                .replace("read-only", "danger-full-access")
                .replace("on-request", "never");
            std::fs::write(config, changed).unwrap();
        }
    }
    assert!(Runtime::continue_from(&tool, &session, test_root, None).is_err());
    let child = continue_running();
    assert_ne!(child.native_id(), session);
    assert_eq!(child.snapshot()["permissionMode"], permission);
    if tool == "codex" {
        assert_eq!(child.snapshot()["model"], running["model"]);
        assert_eq!(child.snapshot()["effort"], running["effort"]);
    }
    assert_eq!(child.snapshot()["state"], "idle");
    assert_eq!(r.snapshot()["turnId"], running["turnId"]);
    assert!(active(&tool, child.native_id()).unwrap());
    assert!(active(&tool, &session).unwrap());
    child
        .send("probe-branch", &id(), None)
        .expect("child input");
    let branch = wait(&child, |v| v["state"] == "idle");
    assert!(branch["messages"].to_string().contains("Reply-9"));
    drop(child);
    let finished = wait(&r, |v| v["state"] == "idle");
    assert!(finished["messages"].to_string().contains("Reply-8"));
    assert!(!finished["messages"].to_string().contains("probe-branch"));
    r.send("probe-original-next", &id(), None)
        .expect("parent still accepts input");
    wait(&r, |v| v["state"] == "idle");
}

#[test]
#[ignore = "explicit opt-in with both providers signed in and no API keys"]
fn subscription_handshake_only() {
    assert!(std::env::var("LIVE_VERIFY_SUBSCRIPTION").is_ok_and(|value| value == "1"));
    for variable in [
        "ANTHROPIC_API_KEY",
        "OPENAI_API_KEY",
        "ANTHROPIC_AUTH_TOKEN",
        "ORKA_TEST_HOME",
    ] {
        assert!(std::env::var_os(variable).is_none());
    }
    let mut confirmed = 0;
    for tool in ["codex", "claude"] {
        let workspace = tempfile::tempdir().unwrap();
        match Runtime::open(tool, None, workspace.path()) {
            Ok(runtime) => {
                let view = runtime.snapshot();
                let opts = runtime.options("model").expect("load signed-in models");
                assert!(!opts["models"].as_array().unwrap().is_empty());
                let full = if tool == "codex" {
                    "Full access"
                } else {
                    "Bypass permissions"
                };
                for mode in ["Plan mode", "Auto mode", full, "Default"] {
                    runtime
                        .configure(&json!({"setting":"permission","value":mode,"confirmed":true}))
                        .expect("apply native session mode");
                    let confirmed = runtime.snapshot();
                    assert_eq!(confirmed["state"], "idle");
                    assert_eq!(
                        confirmed["permissionMode"]
                            .as_str()
                            .unwrap()
                            .split(" · ")
                            .next(),
                        Some(mode)
                    );
                }
                let active = runtime.shareable() && view["state"] == "idle";
                let label = view["accountMode"].as_str().unwrap_or("Unknown");
                eprintln!("{tool} account {label}, available {active}");
                if active && label == "Subscription" && view["messages"] == json!([]) {
                    confirmed += 1;
                }
            }
            Err(error) => eprintln!("{tool} failed to initialize. {error}"),
        }
    }
    assert_eq!(confirmed, 2);
}

#[test]
fn projects_incremental_tool_results_and_ignores_other_turns() {
    let mut s = session(Protocol::Server);
    let item = json!({"id":"native-call","type":"commandExecution","command":"check","env":{"SECRET":"private"}});
    let send = |s: &mut Session, method: &str, params: Value| {
        let mut p = params;
        p["threadId"] = json!("example");
        if p["turnId"].is_null() {
            p["turnId"] = json!("active")
        }
        app_server::event(s, &json!({"method":method,"params":p})).unwrap();
    };
    send(&mut s, "item/started", json!({"item":item}));
    for (turn, text) in [("other", "private\n"), ("active", "testing\nunfinished")] {
        send(
            &mut s,
            "item/commandExecution/outputDelta",
            json!({"turnId":turn,"itemId":"native-call","delta":text}),
        );
    }
    let during = s.snapshot();
    assert_eq!(during["tools"][0]["output"], "testing");
    assert!(!during.to_string().contains("native-call"));
    let mut finished = item;
    finished["exitCode"] = json!(1);
    finished["aggregatedOutput"] = json!("1 failure");
    send(&mut s, "item/completed", json!({"item":finished}));
    let tools = &s.snapshot()["tools"];
    assert_eq!(tools.as_array().unwrap().len(), 1);
    assert_eq!(tools[0]["status"], "failed");
    assert_eq!(tools[0]["output"], "1 failure");
    assert_eq!(tools[0]["id"], during["tools"][0]["id"]);
}

#[test]
fn streaming_and_recorded_tool_blocks_match() {
    let mut s = session(Protocol::Stream);
    let block = json!({"type":"tool_use","id":"opaque","name":"Read","input":{"file_path":"fixture.txt","unrelated":"private"}});
    stream::event(
        &mut s,
        &json!({"type":"stream_event","event":{"content_block":block}}),
    )
    .unwrap();
    let records = [
        json!({"type":"assistant","message":{"content":[block]}}),
        json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"opaque","content":"done"}]}}),
    ];
    for v in &records {
        stream::event(&mut s, v).unwrap();
    }
    let calls = s.snapshot()["tools"].clone();
    assert_eq!(calls[0]["input"], "fixture.txt");
    assert_eq!(calls[0]["status"], "completed");
    assert_eq!(calls[0]["output"], "done");
    assert_eq!(calls, json!(tools::observed(&records)));
    assert!(!calls.to_string().contains("private"));
}

#[test]
fn plan_only_turn_replaces_progress_with_final_text() {
    let mut s = session(Protocol::Server);
    app_server::event(&mut s, &json!({"method":"item/plan/delta","params":{"threadId":"example","turnId":"active","delta":"Planning"}})).unwrap();
    assert_eq!(s.partial, "Planning");
    app_server::event(&mut s,&json!({"method":"item/completed","params":{"threadId":"example","turnId":"active","item":{"type":"plan","text":"Review the draft"}}})).unwrap();
    assert!(s.partial.is_empty());
    assert_eq!(s.messages.len(), 1);
    assert_eq!(s.messages[0]["text"], "Review the draft");
}

#[test]
fn plan_questions_validate_keys_cancel_and_distinguish_permission_requests() {
    use approvals::Reply;
    let mut s = session(Protocol::Server);
    let ask = json!({"id":81,"method":"item/tool/requestUserInput","params":{
        "threadId":"example","turnId":"active","questions":[
            {"id":"format","header":"Format","question":"Choose a format","isOther":false,"isSecret":false,"options":[{"label":"CSV","description":"Spreadsheet"},{"label":"HTML","description":"Web"}]},
            {"id":"label","question":"Enter the label","isSecret":true,"options":null}
        ]
    }});
    assert!(app_server::event(&mut s, &ask).unwrap().is_none());
    let view = s.snapshot();
    assert_eq!(view["state"], "approval");
    let prompt = &view["approval"];
    assert_eq!(prompt["questions"][1]["secret"], true);
    assert_eq!(prompt["questions"][1]["allowOther"], true);
    let id = prompt["id"].as_str().unwrap();
    let answer = json!({"answers":{"q0":["CSV"],"q1":["synthetic value"]}});
    assert!(s.reply(id, Reply::Permission(true)).is_err());
    for invalid in [
        json!({"answers":{"q0":["CSV"]}}),
        json!({"answers":{"q0":["other"],"q1":["test"]}}),
        json!({"answers":{"q0":["CSV","HTML"],"q1":["test"]}}),
        json!({"answers":{"q0":["CSV"],"q1":["x".repeat(4097)]}}),
        json!({"answers":{"q0":["CSV"],"unexpected":["test"]}}),
    ] {
        assert!(s.reply(id, Reply::Questions(&invalid)).is_err());
        assert_eq!(s.snapshot()["approval"], *prompt);
    }
    let resolved =
        json!({"method":"serverRequest/resolved","params":{"threadId":"example","requestId":81}});
    app_server::event(&mut s, &resolved).unwrap();
    assert!(s.approvals.is_empty());
    app_server::event(&mut s, &ask).unwrap();
    assert!(s.reply(id, Reply::Questions(&answer)).is_err());
    let view = s.snapshot();
    let id = view["approval"]["id"].as_str().unwrap();
    assert_eq!(
        s.reply(id, Reply::Questions(&answer)).unwrap(),
        json!({"id":81,"result":{"answers":{"format":{"answers":["CSV"]},"label":{"answers":["synthetic value"]}}}})
    );
    assert!(!s.snapshot().to_string().contains("synthetic value"));
    assert!(s.reply(id, Reply::Questions(&answer)).is_err());
    app_server::event(&mut s, &ask).unwrap();
    let view = s.snapshot();
    let id = view["approval"]["id"].as_str().unwrap();
    assert_eq!(
        s.reply(id, Reply::Questions(&json!({"skip":true})))
            .unwrap(),
        json!({"id":81,"result":{"answers":{}}})
    );
}

#[test]
fn streaming_questions_join_selections_and_keep_owner_answers_private() {
    use approvals::Reply;
    let mut s = session(Protocol::Stream);
    let rows = json!([{"question":"Which colors?","header":"Colors","options":[{"label":"Red","description":"Warm"},{"label":"Blue","description":"Cool"}],"multiSelect":true}]);
    let ask = json!({"type":"control_request","request_id":"abcd","request":{
        "subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":rows,"answers":{"untrusted":"old"}},"permission_suggestions":[{"type":"setMode","mode":"acceptEdits"}]}});
    assert!(stream::event(&mut s, &ask).unwrap().is_none());
    let view = s.snapshot();
    assert_eq!(view["approval"]["questions"][0]["multiSelect"], true);
    let id = view["approval"]["id"].as_str().unwrap();
    let answer = json!({"answers":{"q0":["Red","Blue","Grey"]}});
    assert!(s.reply("wrong", Reply::Questions(&answer)).is_err());
    assert!(s
        .reply(
            id,
            Reply::Questions(&json!({"answers":{"q0":["Red","Red"]}}))
        )
        .is_err());
    assert_eq!(
        s.reply(id, Reply::Questions(&answer)).unwrap(),
        json!({"type":"control_response","response":{"subtype":"success","request_id":"abcd","response":{"behavior":"allow","updatedInput":{"questions":rows,"answers":{"Which colors?":"Red, Blue, Grey"}}}}})
    );
    let history = [
        json!({"type":"assistant","message":{"content":[{"type":"tool_use","id":"plan","name":"AskUserQuestion","input":{"questions":rows}}]}}),
        json!({"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"plan","content":"Red, Blue, Grey"}]}}),
    ];
    for event in &history {
        stream::event(&mut s, event).unwrap();
    }
    assert!(tools::observed(&history).is_empty());
    assert!(!s.snapshot().to_string().contains("Grey"));
    stream::event(&mut s, &ask).unwrap();
    let view = s.snapshot();
    let id = view["approval"]["id"].as_str().unwrap();
    stream::event(
        &mut s,
        &json!({"type":"control_cancel_request","request_id":"abcd"}),
    )
    .unwrap();
    assert!(s.reply(id, Reply::Questions(&answer)).is_err());
    stream::event(&mut s, &ask).unwrap();
    let view = s.snapshot();
    let id = view["approval"]["id"].as_str().unwrap();
    assert_eq!(
        s.reply(id, Reply::Questions(&json!({"skip":true})))
            .unwrap()["response"]["response"]["behavior"],
        "deny"
    );
}

#[test]
fn invalid_or_ambiguous_questions_are_skipped_instead_of_hanging() {
    let duplicate = json!({"id":"same","question":"Title?"});
    for rows in [
        json!([]),
        json!([duplicate, duplicate]),
        json!([{"id":"x","question":"\u{202e}bad"}]),
    ] {
        let mut s = session(Protocol::Server);
        let request = json!({"id":13,"method":"item/tool/requestUserInput","params":{"threadId":"example","turnId":"active","questions":rows}});
        assert_eq!(
            app_server::event(&mut s, &request).unwrap().unwrap()["result"]["answers"],
            json!({})
        );
        assert!(s.approvals.is_empty());
    }
}
