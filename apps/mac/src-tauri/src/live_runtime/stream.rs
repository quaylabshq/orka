use super::{
    approvals, json, pipe, Connection, Pipe, Result, Session, Uuid, Value, MISMATCH, TIMEOUT,
};
use crate::native;
use std::{
    io::Read,
    path::Path,
    process::Stdio,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const RESTRICTED: &[&str] = &["--safe-mode", "--restricted", "--strict-mcp-config"];

pub(super) fn registry() -> Result<Vec<Value>> {
    let error = "Could not verify the original agent's status.";
    let mut cmd = pipe::command("claude", &crate::db::home()?)?;
    let mut child = cmd
        .env("CLAUDE_CONFIG_DIR", native::claude_home()?)
        .args(RESTRICTED)
        .args(["agents", "--json"])
        .stdin(Stdio::null())
        .spawn()
        .map_err(|_| error)?;
    let output = child.stdout.take().ok_or(error)?;
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let rows = serde_json::from_reader::<_, Vec<Value>>(output.take(4 * 1024 * 1024));
        let _ = tx.send(rows);
    });
    let until = Instant::now() + TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(None) if Instant::now() < until => thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error.into());
            }
        }
    }
    let rows = rx
        .recv_timeout(until.saturating_duration_since(Instant::now()))
        .map_err(|_| error)?
        .map_err(|_| error)?;
    if rows.iter().any(|row| row["sessionId"].as_str().is_none()) {
        return Err(error.into());
    }
    Ok(rows)
}

fn agents(id: &str) -> Result<Vec<Value>> {
    Ok(registry()?
        .into_iter()
        .filter(|row| row["sessionId"] == id)
        .collect())
}

pub(super) fn active(id: &str) -> Result<bool> {
    Ok(!agents(id)?.is_empty())
}

pub(super) fn only_writer(c: &Connection) -> Result<()> {
    let rows = agents(&c.session.id)?;
    let [agent] = rows.as_slice() else {
        return Err(MISMATCH.into());
    };
    if agent["pid"] != c.pipe.pid()
        || agent["cwd"]
            .as_str()
            .and_then(|dir| Path::new(dir).canonicalize().ok())
            .as_ref()
            != Some(&c.session.root)
    {
        return Err(MISMATCH.into());
    }
    Ok(())
}

pub(super) fn keyed(account: &Value) -> bool {
    account["apiKeySource"] == "ANTHROPIC_API_KEY"
        && account["tokenSource"] == "none"
        && account["apiProvider"] == "firstParty"
}

pub(super) fn open(mut session: Session) -> Result<Connection> {
    let mut cmd = pipe::command("claude", &session.root)?;
    cmd.env("CLAUDE_CONFIG_DIR", native::claude_home()?)
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
        .env("DISABLE_AUTOUPDATER", "1")
        .args(RESTRICTED)
        .args([
            "-p",
            "--disable-slash-commands",
            "--verbose",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--include-partial-messages",
            "--replay-user-messages",
            "--permission-prompt-tool",
            "stdio",
            "--tools",
            "Read,Edit",
            "--settings",
            r#"{"permissions":{"ask":["Read","Edit"]}}"#,
        ]);
    let key = std::env::var_os("ANTHROPIC_API_KEY").filter(|v| !v.is_empty());
    if let Some(key) = &key {
        cmd.arg("--bare").env("ANTHROPIC_API_KEY", key);
    }
    #[cfg(test)]
    if let Ok(origin) = std::env::var("ANTHROPIC_BASE_URL") {
        if origin.starts_with("http://127.0.0.1:")
            && key.as_deref() == Some(std::ffi::OsStr::new("local-fixture"))
            && std::env::var_os("ORKA_TEST_HOME").is_some()
        {
            cmd.env("ANTHROPIC_BASE_URL", origin);
        }
    }
    if session.id.is_empty() {
        session.id = Uuid::new_v4().to_string();
        cmd.arg("--session-id");
    } else {
        cmd.arg("--resume");
    }
    let mut c = Connection {
        pipe: Pipe::start(cmd.arg(&session.id))?,
        session,
    };
    let init = control(&mut c, "initialize")?;
    if init["current_permission_mode"] != "default"
        || init["pid"] != c.pipe.pid()
        || (key.is_some() && !keyed(&init["account"]))
    {
        return Err(MISMATCH.into());
    }
    c.session.shareable = key.is_some();
    only_writer(&c)?;
    Ok(c)
}

pub(super) fn control(c: &mut Connection, action: &str) -> Result<Value> {
    let id = Uuid::new_v4().to_string();
    c.write(json!({"type":"control_request","request_id":id,"request":{"subtype":action}}))?;
    let mut v =
        c.until(|_, v| v["type"] == "control_response" && v["response"]["request_id"] == id)?;
    if v["response"]["subtype"] != "success" {
        return Err(MISMATCH.into());
    }
    Ok(v["response"]["response"].take())
}

pub(super) fn send(c: &mut Connection, text: &str, id: &str, redirect: bool) -> Result<()> {
    let mut prompt = json!({
        "type":"user","uuid":id,"origin":{"kind":"human"},"session_id":c.session.id,
        "parent_tool_use_id":null,"message":{"role":"user","content":text}
    });
    if redirect {
        prompt["priority"] = json!("now");
    }
    c.write(prompt)
}

pub(super) fn event(s: &mut Session, v: &Value) -> Result<Option<Value>> {
    if !v["session_id"].is_null() && v["session_id"] != s.id {
        return Err(MISMATCH.into());
    }
    match v["type"].as_str() {
        Some("system") if v["subtype"] == "init" => {
            if v["permissionMode"] != "default"
                || !v["mcp_servers"].as_array().is_some_and(Vec::is_empty)
                || !v["tools"]
                    .as_array()
                    .is_some_and(|tools| tools.iter().all(|t| t == "Read" || t == "Edit"))
                || (s.shareable && v["apiKeySource"] != "ANTHROPIC_API_KEY")
            {
                return Err(MISMATCH.into());
            }
        }
        Some("user") if v["isReplay"] == true && v["session_id"] == s.id => {
            let id = v["uuid"].as_str().ok_or(MISMATCH)?;
            s.record_input(id, v["message"]["content"].as_str().ok_or(MISMATCH)?)?;
            s.turn = Some(id.into());
        }
        Some("stream_event") if v["event"]["delta"]["type"] == "text_delta" => {
            if let Some(text) = v["event"]["delta"]["text"].as_str() {
                s.partial.push_str(text);
            }
        }
        Some("assistant")
            if v["message"]["model"] != "<synthetic>" && v["parent_tool_use_id"].is_null() =>
        {
            if let Some(blocks) = v["message"]["content"].as_array() {
                for block in blocks.iter().filter(|b| b["type"] == "text") {
                    s.assistant(block["text"].as_str().unwrap_or_default());
                }
            }
        }
        Some("result") => s.complete(v["is_error"] == true),
        Some("control_request") => {
            return Ok(approvals::request(s, &v["request_id"], &v["request"]));
        }
        Some("control_cancel_request")
            if s.approval
                .as_ref()
                .is_some_and(|a| a.matches(&v["request_id"])) =>
        {
            s.approval = None
        }
        _ => (),
    }
    Ok(None)
}
