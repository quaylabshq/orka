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
}

#[test]
fn personal_or_unverified_logins_cannot_accept_team_commands() {
    let mut account = json!({"requiresOpenaiAuth":true,"account":{"type":"apiKey"}});
    assert!(app_server::keyed(&account));
    account["requiresOpenaiAuth"] = json!(false);
    assert!(!app_server::keyed(&account));
    account["requiresOpenaiAuth"] = json!(true);
    account["account"]["type"] = json!("chatgpt");
    assert!(!app_server::keyed(&account));
    assert!(!app_server::keyed(&Value::Null));

    let mut account = json!({
        "apiKeySource":"ANTHROPIC_API_KEY","tokenSource":"none","apiProvider":"firstParty"
    });
    assert!(stream::keyed(&account));
    account["tokenSource"] = json!("oauth");
    assert!(!stream::keyed(&account));
    account["tokenSource"] = json!("none");
    account["apiProvider"] = json!("unknown");
    assert!(!stream::keyed(&account));
    assert!(!stream::keyed(&Value::Null));
}

#[test]
fn records_only_matching_input_and_visible_messages() {
    let mut s = session(Protocol::Server);
    s.pending = Some(("expected".into(), "hello".into()));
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
fn rejects_unrelated_and_elevated_requests() {
    let mut s = session(Protocol::Server);
    let v = json!({"id":12,"method":"item/commandExecution/requestApproval",
        "params":{"threadId":"example","turnId":"active","command":"untrusted"}});
    let reply = app_server::event(&mut s, &v).unwrap().unwrap();
    assert_eq!(reply["id"], 12);
    assert!(reply["error"].is_object());
    let event = json!({"method":"item/agentMessage/delta","params":{
        "threadId":"another","turnId":"active","delta":"unrelated"}});
    app_server::event(&mut s, &event).unwrap();
    assert!(s.partial.is_empty());
    s.shareable = true;
    let event = json!({"method":"account/updated","params":{"authMode":"chatgpt"}});
    assert!(app_server::event(&mut s, &event).is_err());
}

#[test]
fn filters_tool_outputs_and_scope_changes() {
    let mut s = session(Protocol::Stream);
    let input =
        json!({"type":"user","message":{"content":[{"type":"tool_result","content":"private"}]}});
    let reply = json!({"type":"assistant","message":{"content":[
        {"type":"thinking","text":"private"}, {"type":"text","text":"public"},
        {"type":"tool_use","text":"private"}
    ]}});
    stream::event(&mut s, &input).unwrap();
    stream::event(&mut s, &reply).unwrap();
    assert_eq!(s.messages.len(), 1);
    assert_eq!(s.messages[0]["text"], "public");
    assert!(!s.snapshot().to_string().contains("private"));
    assert!(stream::event(&mut s, &json!({"type":"result","session_id":"wrong"})).is_err());
}

#[cfg(unix)]
#[test]
fn approval_is_bound_to_a_single_unchanged_safe_file() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let mut s = session(Protocol::Server);
    s.root = dir.path().canonicalize().unwrap();
    fs::write(s.root.join("file.txt"), "one").unwrap();
    fs::write(s.root.join("key.txt"), "token=private").unwrap();
    std::os::unix::fs::symlink("file.txt", s.root.join("link.txt")).unwrap();
    fs::hard_link(s.root.join("file.txt"), s.root.join("alias.txt")).unwrap();
    let request = |s: &mut Session, path: &str| {
        approvals::request(
            s,
            &json!(1),
            &json!({"tool":"read_project_file","arguments":{"file_path":path}}),
        )
    };
    for path in ["../file.txt", ".env", "/etc/passwd", "link.txt", "unknown"] {
        assert_eq!(request(&mut s, path).unwrap()["result"]["success"], false);
    }
    for path in ["alias.txt", "key.txt"] {
        assert!(request(&mut s, path).is_none());
        let blocked = s.approval.take().unwrap().answer(&mut s, true);
        assert_eq!(blocked["result"]["success"], false);
        assert!(!blocked.to_string().contains("private"));
    }
    fs::remove_file(s.root.join("alias.txt")).unwrap();
    let edit = |s: &mut Session| {
        approvals::request(
            s,
            &json!(2),
            &json!({"tool":"edit_project_file","arguments":{
                "file_path":"file.txt","old_string":"one","new_string":"two"
            }}),
        )
    };
    assert!(edit(&mut s).is_none());
    assert_eq!(s.snapshot()["state"], "approval");
    fs::write(s.root.join("file.txt"), "one changed").unwrap();
    let stale = s.approval.take().unwrap().answer(&mut s, true);
    assert_eq!(stale["result"]["success"], false);
    assert!(edit(&mut s).is_none());
    let approval = s.approval.take().unwrap();
    assert!(approval.preview()["description"]
        .as_str()
        .unwrap()
        .contains("two"));
    assert_eq!(approval.answer(&mut s, true)["result"]["success"], true);
    assert_eq!(
        fs::read_to_string(s.root.join("file.txt")).unwrap(),
        "two changed"
    );
    s.assistant("done");
    assert_eq!(s.messages[0]["files"], json!(["file.txt"]));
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
    let wait = |r: &Runtime, condition: fn(&Value) -> bool| {
        let start = Instant::now();
        loop {
            let v = r.snapshot();
            if condition(&v) {
                return v;
            }
            assert!(
                start.elapsed() < TIMEOUT && v["state"] != "offline",
                "state {:?}, error {:?}",
                v["state"],
                v["error"]
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let r = Runtime::open(&tool, None, &cwd).expect("opening");
    let session = r.native_id().to_owned();
    assert!(active(&tool, &session).unwrap());
    assert!(Runtime::open(&tool, Some(&session), &cwd).is_err());
    assert_eq!(r.shareable(), tool == "claude");
    let id = || Uuid::new_v4().to_string();
    r.send("probe-one", &id(), None).expect("start");
    let view = wait(&r, |v| v["partial"].is_string() && v["partial"] != "");
    assert!(r.send("probe-stale", &id(), Some("stale")).is_err());
    r.send("probe-two", &id(), view["turnId"].as_str())
        .expect("steer");
    let final_view = wait(&r, |v| v["state"] == "idle");
    assert!(final_view["messages"].to_string().contains("Reply-2"));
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
    r.send("probe-tool", &id(), None).expect("tool input");
    for instruction in ["Read fixture.txt", "Edit fixture.txt"] {
        let review = wait(&r, |v| v["state"] == "approval");
        assert!(review["approval"]["description"]
            .as_str()
            .unwrap()
            .starts_with(instruction));
        assert!(r.approve("invalid", true).is_err());
        r.approve(review["approval"]["id"].as_str().unwrap(), true)
            .expect("allow");
    }
    let last = wait(&r, |v| v["state"] == "idle");
    assert_eq!(
        std::fs::read_to_string(cwd.join("fixture.txt")).unwrap(),
        "reviewed change"
    );
    assert!(last["messages"].to_string().contains("fixture.txt"));
    assert!(!last["messages"].to_string().contains("fixture-body"));
    drop(r);
    assert!(!active(&tool, &session).unwrap());
    let r = crate::live::tests::reopen(&tool, &session, &cwd);
    assert_eq!(r.native_id(), session);
    r.send("probe-after", &id(), None).expect("resumed input");
    let last = wait(&r, |v| v["state"] == "idle");
    assert_eq!(last["messages"].as_array().unwrap().len(), 2);
}
