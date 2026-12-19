//! A real local server with two independent clients and a loopback model.
use super::*;
use crate::live_runtime::Runtime;

fn wait(c: &mut Connection, ready: fn(&Session) -> bool) {
    c.drain().unwrap();
    if !ready(&c.session) {
        c.until(|s, _| ready(s)).expect("native event");
    }
}

fn original(cwd: &Path) -> Connection {
    let home = native::codex_home().unwrap();
    let session = Session::new(Protocol::Server, cwd.into(), None);
    let mut c = initialize(session, Pipe::shared(&home).unwrap(), &home).unwrap();
    let account = read_account(&mut c).unwrap();
    assert_eq!(account_mode(&account), "Local");
    let result = rpc(&mut c, "thread/start", json!({"cwd":cwd})).unwrap();
    assert_eq!(result["modelProvider"], "fixture");
    c.session.id = result["thread"]["id"].as_str().unwrap().to_owned();
    c.session.joined = true;
    bind_settings(&mut c.session, &result, &account).unwrap();
    c
}

fn prompt(c: &mut Connection, text: &str) {
    let input = json!({"threadId":c.session.id,"input":[{"type":"text","text":text}]});
    rpc(c, "turn/start", input).unwrap();
    if c.session.turn.is_none() {
        c.until(|s, _| s.turn.is_some()).expect("start native turn");
    }
}

#[test]
#[ignore = "run scripts/live-session-probe/shared-thread.mjs in a temporary profile"]
fn exercise_shared_thread() {
    let cwd = workspace();
    let root = cwd.parent().unwrap();
    let mut owner = original(&cwd);
    let id = owner.session.id.clone();
    prompt(&mut owner, "probe-one");
    wait(&mut owner, |s| s.partial.starts_with("Reply-1"));
    assert!(Runtime::join(&id, root, None).is_err());

    let live = crate::live::tests::join_shared(&id, &cwd, None);
    assert_eq!(live.native_id(), id);
    live.interrupt_if_current("earlier-turn").unwrap();
    let view = live.snapshot();
    assert_eq!(view["state"], "working");
    assert_eq!(view["turnId"], owner.session.turn.as_deref().unwrap());
    assert_eq!(view["partial"], owner.session.partial);
    assert_eq!(view["messages"], json!([]));
    let steer = Uuid::new_v4().to_string();
    assert!(live.send("probe-stale", &steer, Some("wrong")).is_err());
    live.send("probe-steer", &steer, view["turnId"].as_str())
        .unwrap();
    wait(&mut owner, |s| s.turn.is_none());
    wait(&mut live.connection.lock().unwrap(), |s| s.turn.is_none());
    assert_eq!(live.snapshot()["messages"][0]["commandId"], steer);
    assert!(owner
        .session
        .messages
        .iter()
        .any(|m| m["text"] == "probe-steer"));

    let queued = Uuid::new_v4().to_string();
    let images = Images::parse(&json!({"images":[crate::live_runtime::images::PIXEL]})).unwrap();
    live.send_with_images("probe-review", &queued, None, &images)
        .expect("queue on shared server");
    wait(&mut owner, |s| !s.approvals.is_empty());
    wait(&mut live.connection.lock().unwrap(), |s| {
        !s.approvals.is_empty()
    });
    let pending = live.snapshot();
    assert!(!pending.to_string().contains("data:image/"));
    assert_eq!(pending["turnId"], owner.session.turn.as_deref().unwrap());
    assert!(pending["messages"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["commandId"] == queued));
    let file = cwd.join("fixture.txt");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "fixture-body");
    live.approve(pending["approval"]["id"].as_str().unwrap(), true)
        .expect("review in Live");
    wait(&mut owner, |s| s.turn.is_none());
    wait(&mut live.connection.lock().unwrap(), |s| s.turn.is_none());
    assert!(owner.session.approvals.is_empty());
    assert_eq!(std::fs::read_to_string(file).unwrap(), "reviewed change");

    prompt(&mut owner, "probe-from-original");
    wait(&mut owner, |s| s.turn.is_none());
    wait(&mut live.connection.lock().unwrap(), |s| {
        s.messages
            .last()
            .is_some_and(|m| m["text"].as_str().is_some_and(|t| t.starts_with("Reply-5")))
    });
    let view = live.snapshot();
    let inputs = view["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "user")
        .collect::<Vec<_>>();
    assert_eq!(inputs.len(), 3);
    assert_eq!(inputs[2]["text"], "probe-from-original");
    assert!(inputs[2].get("commandId").is_none());
    drop(live);

    prompt(&mut owner, "probe-after-detach");
    wait(&mut owner, |s| s.turn.is_none());
    let loaded = rpc(&mut owner, "thread/loaded/list", json!({})).unwrap();
    assert_eq!(loaded["data"], json!([id]));
    assert!(owner.session.messages.last().unwrap()["text"]
        .as_str()
        .unwrap()
        .starts_with("Reply-6"));
}

fn workspace() -> std::path::PathBuf {
    let cwd = std::env::current_dir().unwrap();
    let root = cwd.parent().unwrap();
    assert_eq!(
        root.parent().unwrap(),
        Path::new("/tmp").canonicalize().unwrap()
    );
    assert!(root
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("room-"));
    assert_eq!(crate::db::home().unwrap(), root.join("home"));
    assert_eq!(native::codex_home().unwrap(), root.join("home/rpc"));

    cwd
}

#[test]
#[ignore = "run scripts/live-session-probe/shared-thread.mjs in a temporary profile"]
fn exercise_shared_start() {
    let cwd = workspace();
    let compatible = std::env::var("TEST_SERVER").unwrap() == "restricted";
    let live = Runtime::start("codex", None, &cwd, None, true).expect("new Live thread");
    let id = live.native_id();
    let view = live.snapshot();
    assert_eq!(view["connection"] == "shared", compatible);
    assert_eq!(view["permissionMode"], "Read only · Ask when needed");
    live.configure(&json!({"setting":"permission","value":"Full access","confirmed":true}))
        .expect("owner selects mode");
    assert_eq!(live.snapshot()["permissionMode"], "Full access · Never ask");
    live.send("probe-live-start", &Uuid::new_v4().to_string(), None)
        .expect("first Live message");
    wait(&mut live.connection.lock().unwrap(), |s| s.turn.is_none());
    let home = native::codex_home().unwrap();
    let session = Session::new(Protocol::Server, cwd.clone(), None);
    let mut native = initialize(session, Pipe::shared(&home).unwrap(), &home).unwrap();
    let loaded = rpc(&mut native, "thread/loaded/list", json!({})).unwrap();
    if !compatible {
        assert_eq!(loaded["data"], json!([]));
        return;
    }
    assert_eq!(loaded["data"], json!([id]));
    let account = read_account(&mut native).unwrap();
    let result = rpc(
        &mut native,
        "thread/resume",
        json!({"threadId":id,"excludeTurns":true}),
    )
    .unwrap();
    assert_eq!(result["thread"]["id"], id);
    native.session.id = id.to_owned();
    native.session.joined = true;
    bind_settings(&mut native.session, &result, &account).unwrap();
    assert_eq!(native.session.permission_mode, "Full access · Never ask");
    prompt(&mut native, "probe-native-follow");
    wait(&mut native, |s| s.turn.is_none());
    wait(&mut live.connection.lock().unwrap(), |s| {
        s.messages.len() == 4
    });
    let messages = live.snapshot()["messages"].clone();
    assert_eq!(messages[2]["text"], "probe-native-follow");
    assert!(messages[2].get("commandId").is_none());
    assert_eq!(messages[3]["text"], "Reply-2 from local fixture.");

    prompt(&mut native, "probe-native-stop");
    wait(&mut native, |s| s.partial.starts_with("Reply-3"));
    let turn = native.session.turn.clone().unwrap();
    rpc(
        &mut native,
        "turn/interrupt",
        json!({"threadId":id,"turnId":turn}),
    )
    .unwrap();
    wait(&mut native, |s| s.turn.is_none());
    wait(&mut live.connection.lock().unwrap(), |s| s.turn.is_none());
    let resumed = Uuid::new_v4().to_string();
    live.send("probe-after-stop", &resumed, None)
        .expect("continue stopped thread");
    wait(&mut native, |s| {
        s.messages
            .last()
            .is_some_and(|m| m["text"] == "Reply-4 from local fixture.")
    });
    wait(&mut live.connection.lock().unwrap(), |s| s.turn.is_none());
    assert!(live.snapshot()["messages"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["commandId"] == resumed));
    assert_eq!(native.session.id, id);
}

#[test]
#[ignore = "requires the isolated installed-provider fixture"]
fn exercise_private_release() {
    let cwd = workspace();
    let mut native = private_writer(&cwd);
    let id = native.session.id.clone();
    prompt(&mut native, "probe-before-stop");
    wait(&mut native, |s| !s.partial.is_empty());
    stop_original(&mut native);
    crate::live::tests::recover_queued(&id, &cwd, || drop(native));
}

#[test]
#[ignore = "requires the isolated installed-provider fixture"]
fn exercise_moved_stop() {
    let cwd = workspace();
    let mut owner = original(&cwd);
    let id = owner.session.id.clone();
    prompt(&mut owner, "probe-before-move");
    wait(&mut owner, |s| !s.partial.is_empty());
    let turn = owner.session.turn.clone().unwrap();
    let interrupt = std::env::var("TEST_SERVER").unwrap() == "during";
    if !interrupt {
        stop_original(&mut owner);
    }
    let live = crate::live::tests::join_shared(&id, &cwd, interrupt.then_some(&turn));
    assert_eq!(live.snapshot()["state"], "idle");
    let command = Uuid::new_v4().to_string();
    live.send("probe-after-move", &command, None).unwrap();
    wait(&mut owner, |s| {
        s.messages
            .last()
            .is_some_and(|m| m["text"] == "Reply-2 from local fixture.")
    });
    wait(&mut live.connection.lock().unwrap(), |s| s.turn.is_none());
    assert_eq!(live.native_id(), id);
    assert_eq!(
        live.snapshot()["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["commandId"] == command)
            .count(),
        1
    );
    prompt(&mut owner, "probe-back-in-place");
    wait(&mut owner, |s| {
        s.messages
            .last()
            .is_some_and(|m| m["text"] == "Reply-3 from local fixture.")
    });
    prompt(&mut owner, "probe-stop-here");
    wait(&mut live.connection.lock().unwrap(), |s| {
        s.partial.starts_with("Reply-4")
    });
    live.interrupt().expect("stop from the second client");
    live.send("probe-immediate", &Uuid::new_v4().to_string(), None)
        .expect("send immediately after Stop");
    wait(&mut owner, |s| {
        s.messages
            .last()
            .is_some_and(|m| m["text"] == "Reply-5 from local fixture.")
    });
    assert_eq!(
        rpc(&mut owner, "thread/loaded/list", json!({})).unwrap()["data"],
        json!([id])
    );
}

fn private_writer(cwd: &Path) -> Connection {
    let home = native::codex_home().unwrap();
    let session = Session::new(Protocol::Server, cwd.into(), None);
    let mut native = initialize(session, private_pipe(cwd, &home).unwrap(), &home).unwrap();
    let result = rpc(&mut native, "thread/start", json!({"cwd":cwd})).unwrap();
    let id = result["thread"]["id"].as_str().unwrap().to_owned();
    native.session.id = id.clone();
    native.session.joined = true;
    let account = read_account(&mut native).unwrap();
    bind_settings(&mut native.session, &result, &account).unwrap();
    native
}

fn stop_original(native: &mut Connection) {
    let turn = native.session.turn.clone().unwrap();
    let id = native.session.id.clone();
    rpc(
        native,
        "turn/interrupt",
        json!({"threadId":id,"turnId":turn}),
    )
    .unwrap();
    wait(native, |s| s.turn.is_none());
}

#[test]
#[ignore = "requires the isolated installed-provider fixture"]
fn exercise_private_continue() {
    let cwd = workspace();
    let mut owner = private_writer(&cwd);
    let id = owner.session.id.clone();
    prompt(&mut owner, "probe-private");
    let mode = std::env::var("TEST_SERVER").unwrap();
    if mode == "finished" {
        wait(&mut owner, |s| s.turn.is_none());
    } else {
        wait(&mut owner, |s| !s.partial.is_empty());
        if mode == "stopped" {
            stop_original(&mut owner);
        }
    }
    crate::live::tests::continue_private(&id, &cwd, || {
        if mode == "active" {
            stop_original(&mut owner);
        } else if mode == "finishing" {
            wait(&mut owner, |s| s.turn.is_none());
        }
    });
    owner.drain().unwrap();
    assert!(owner.session.turn.is_none());
    assert!(!owner
        .session
        .messages
        .iter()
        .any(|m| m["text"] == "probe-immediate"));
}
