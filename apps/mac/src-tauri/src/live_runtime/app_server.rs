use super::{approvals, json, pipe, Connection, Pipe, Result, Session, Uuid, Value, MISMATCH};
use crate::native;
use std::{fs::OpenOptions, io::ErrorKind, path::Path};

const DISABLED: &[&str] = &[
    "hooks",
    "shell_tool",
    "unified_exec",
    "shell_snapshot",
    "plugins",
    "apps",
    "multi_agent",
    "computer_use",
    "view_image",
    "image_generation",
    "goals",
    "code_mode",
    "memories",
];

/// The native writer holds this lock even between turns. Merely reading
/// history through a second app-server cannot tell us who owns the thread.
pub(super) fn active(id: &str) -> Result<bool> {
    let locks = native::codex_home()?.join("thread-writer-locks");
    let unknown = "Cannot verify that the original session has released control.";
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    match options.open(locks.join(format!("{id}.lock"))) {
        Ok(file) => match fs2::FileExt::try_lock_shared(&file) {
            Ok(()) => Ok(false),
            Err(error) if error.kind() == ErrorKind::WouldBlock => Ok(true),
            Err(_) => Err(unknown.into()),
        },
        Err(error) if error.kind() == ErrorKind::NotFound && locks.is_dir() => Ok(false),
        Err(_) => Err(unknown.into()),
    }
}

fn same_path(value: &Value, expected: &Path) -> bool {
    let Some(path) = value
        .as_str()
        .and_then(|path| Path::new(path).canonicalize().ok())
    else {
        return false;
    };
    path.is_dir() && expected.canonicalize().is_ok_and(|root| root == path)
}

pub(super) fn keyed(auth: &Value) -> bool {
    auth["account"]["type"] == "apiKey" && auth["requiresOpenaiAuth"] == true
}

pub(super) fn open(session: Session) -> Result<Connection> {
    let home = native::codex_home()?;
    let mut cmd = pipe::command("codex", &session.root)?;
    cmd.env("CODEX_HOME", &home).args([
        "app-server",
        "--stdio",
        "-c",
        "notify=[]",
        "-c",
        "web_search=\"disabled\"",
    ]);
    for feature in DISABLED {
        cmd.args(["--disable", feature]);
    }
    let mut c = Connection {
        pipe: Pipe::start(&mut cmd)?,
        session,
    };
    let init = rpc(
        &mut c,
        "initialize",
        json!({
            "clientInfo":{"name":"orka","version":env!("CARGO_PKG_VERSION")},
            "capabilities":{"experimentalApi":true}
        }),
    )?;
    if !same_path(&init["codexHome"], &home) {
        return Err(MISMATCH.into());
    }
    c.write(json!({"method":"initialized"}))?;
    let cwd = c.session.root.clone();
    let config = rpc(&mut c, "config/read", json!({"cwd":cwd}))?;
    let config = &config["config"];
    if DISABLED
        .iter()
        .any(|name| config["features"][name] != false)
        || config["web_search"] != "disabled"
    {
        return Err(MISMATCH.into());
    }
    // Config merges maps. An empty map does not disable inherited servers.
    let mut servers = json!({});
    if let Some(installed) = config["mcp_servers"].as_object() {
        for name in installed.keys() {
            servers[name] = json!({"enabled":false});
        }
    }
    let account = rpc(&mut c, "account/read", json!({"refreshToken":false}))?;
    if account["requiresOpenaiAuth"] == true && account["account"].is_null() {
        return Err("Sign in to the local agent before starting a session.".into());
    }
    let mut params = json!({
        "cwd":cwd, "sandbox":"read-only","approvalPolicy":"on-request",
        "approvalsReviewer":"user","config":{"mcp_servers":servers}
    });
    let method = if c.session.id.is_empty() {
        params["dynamicTools"] = approvals::tools();
        "thread/start"
    } else {
        params["threadId"] = json!(c.session.id);
        params["excludeTurns"] = json!(true);
        "thread/resume"
    };
    let result = rpc(&mut c, method, params)?;
    let thread = &result["thread"];
    let id = thread["id"].as_str().ok_or(MISMATCH)?;
    if !same_path(&thread["cwd"], &cwd)
        || (!c.session.id.is_empty() && c.session.id != id)
        || thread["status"]["type"] != "idle"
        || result["sandbox"]["type"] != "readOnly"
        || result["sandbox"]["networkAccess"] != false
        || result["approvalPolicy"] != "on-request"
        || result["approvalsReviewer"] != "user"
    {
        return Err(MISMATCH.into());
    }
    c.session.id = id.into();
    c.session.shareable = result["modelProvider"] == "openai" && keyed(&account);
    Ok(c)
}

pub(super) fn rpc(c: &mut Connection, method: &str, params: Value) -> Result<Value> {
    let id = Uuid::new_v4().to_string();
    c.write(json!({"id":id, "method":method, "params":params}))?;
    let mut reply = c.until(|_, v| v["id"] == id && v["method"].is_null())?;
    if !reply["error"].is_null() || !reply["result"].is_object() {
        return Err(MISMATCH.into());
    }
    Ok(reply["result"].take())
}

pub(super) fn verify(c: &mut Connection) -> Result<()> {
    if !active(&c.session.id)?
        || (c.session.shareable && !keyed(&rpc(c, "account/read", json!({"refreshToken":false}))?))
    {
        return Err(MISMATCH.into());
    }
    Ok(())
}

pub(super) fn send(c: &mut Connection, text: &str, id: &str, target: Option<&str>) -> Result<()> {
    let mut input = json!({
        "threadId":c.session.id, "clientUserMessageId":id, "input":[{"type":"text","text":text}]
    });
    if let Some(turn) = target {
        input["expectedTurnId"] = json!(turn);
        if rpc(c, "turn/steer", input)?["turnId"] != turn {
            return Err(MISMATCH.into());
        }
    } else {
        let reply = rpc(c, "turn/start", input)?;
        let turn = reply["turn"]["id"].as_str().ok_or(MISMATCH)?;
        if c.session.turn.as_deref().is_some_and(|value| value != turn) {
            return Err(MISMATCH.into());
        }
        c.session.turn = Some(turn.to_owned());
    }
    Ok(())
}

pub(super) fn event(s: &mut Session, v: &Value) -> Result<Option<Value>> {
    let Some(method) = v["method"].as_str() else {
        return Ok(None);
    };
    let p = &v["params"];
    if method == "account/updated" && s.shareable && p["authMode"] != "apikey" {
        return Err(MISMATCH.into());
    }
    let in_turn =
        p["threadId"] == s.id && s.turn.as_deref().is_some_and(|turn| p["turnId"] == turn);
    if !v["id"].is_null() {
        if method == "item/tool/call" && in_turn {
            return Ok(approvals::request(s, &v["id"], p));
        }
        return Ok(Some(
            json!({"id":v["id"],"error":{"code":-32601,"message":"Request not permitted"}}),
        ));
    }
    if p["threadId"] != s.id {
        return Ok(None);
    }
    match method {
        "turn/started" => {
            let turn = p["turn"]["id"].as_str().ok_or(MISMATCH)?;
            if s.pending.is_none() || s.turn.as_deref().is_some_and(|id| id != turn) {
                return Err(MISMATCH.into());
            }
            s.turn = Some(turn.into());
        }
        "item/agentMessage/delta" if in_turn => {
            if let Some(delta) = p["delta"].as_str() {
                s.partial.push_str(delta);
            }
        }
        "item/completed" if in_turn => {
            let item = &p["item"];
            match item["type"].as_str() {
                Some("userMessage") => s.record_input(
                    item["clientId"].as_str().ok_or(MISMATCH)?,
                    item["content"][0]["text"].as_str().ok_or(MISMATCH)?,
                )?,
                Some("agentMessage") => s.assistant(item["text"].as_str().unwrap_or_default()),
                _ => (),
            }
        }
        "turn/completed" if s.turn.as_deref() == p["turn"]["id"].as_str() => {
            s.complete(p["turn"]["status"] == "failed");
        }
        "serverRequest/resolved"
            if s.approval
                .as_ref()
                .is_some_and(|a| a.matches(&p["requestId"])) =>
        {
            s.approval = None
        }
        "thread/closed" | "mcpServer/startupStatus/updated" => return Err(MISMATCH.into()),
        _ => (),
    }
    Ok(None)
}
