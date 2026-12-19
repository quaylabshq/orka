//! Deliver a plain-text peer message to the existing local writer. A successful
//! submission can still be held or refused by the recipient's inbound policy.
//! Only the original session's transcript confirms consumption.
use super::{json, stream, valid_id, workspace, Result, Uuid, Value, MISMATCH, UNKNOWN};
use std::{
    fs,
    path::{Path, PathBuf},
};

const PREFIX: &str = "live-delivery-";
const UNAVAILABLE: &str =
    "This session can’t receive live messages. Keep watching or resume it once the original closes.";

pub(crate) struct Peer {
    id: String,
    root: PathBuf,
    pid: u32,
    started_at: u64,
}

impl Peer {
    pub(crate) fn attach(id: &str, root: &Path) -> Result<Self> {
        valid_id(id)?;
        let root = workspace(root)?;
        let row = stream::single_writer(id, &root)?;
        let pid = row["pid"]
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .filter(|&p| p > 1)
            .ok_or(MISMATCH)?;
        let peer = Self {
            id: id.into(),
            root,
            pid,
            started_at: row["startedAt"].as_u64().ok_or(MISMATCH)?,
        };
        // The registry includes sessions launched without an inbox. Inspect the
        // writer's open files only. Delivery always goes through the public API.
        #[cfg(target_os = "macos")]
        check_inbox(pid)?;
        // Exercise the exact command under the current plugin policy without
        // sending anything into the conversation.
        peer.submit(None, &Uuid::new_v4().to_string())
            .map_err(|_| UNAVAILABLE)?;
        peer.verify()?;
        Ok(peer)
    }

    pub(crate) fn verify(&self) -> Result<()> {
        let row = stream::single_writer(&self.id, &self.root)?;
        if row["pid"] != self.pid || row["startedAt"] != self.started_at {
            return Err(MISMATCH.into());
        }
        Ok(())
    }

    pub(crate) fn send(&self, text: &str, command_id: &str) -> Result<()> {
        valid_id(command_id)?;
        if text.trim().is_empty() {
            return Err("Enter a message.".into());
        }
        if text.len() > 65536 || text.contains('\0') {
            return Err("Send up to 64 KiB of plain text.".into());
        }
        self.verify()?;
        self.submit(Some(text), command_id)
    }

    fn submit(&self, text: Option<&str>, command_id: &str) -> Result<()> {
        // A plain-text message never becomes a slash command, CLI argument,
        // executable source or environment variable. No plugin is installed.
        let dir = stage(&self.id, text, command_id).map_err(|_| UNAVAILABLE)?;
        let mut cmd = stream::command(dir.path())?;
        cmd.env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
            .env("DISABLE_AUTOUPDATER", "1")
            // If the command is unavailable, prevent fallback to inference.
            .env("ANTHROPIC_BASE_URL", "http://127.0.0.1:0")
            .args([
                "--restricted",
                "--strict-mcp-config",
                "--setting-sources",
                "",
                "--tools",
                "SendMessage",
                "--permission-mode",
                "dontAsk",
                "--no-session-persistence",
                "--output-format",
                "json",
                "--plugin-dir",
            ])
            .arg(dir.path())
            .args(["-p", "/live-deliver"]);
        receipt(&stream::query(cmd).map_err(|_| UNKNOWN)?, command_id)
    }
}

#[cfg(target_os = "macos")]
fn check_inbox(pid: u32) -> Result<()> {
    let mut cmd = std::process::Command::new("/usr/sbin/lsof");
    cmd.env_clear()
        .args(["-nP", "-a", "-p", &pid.to_string(), "-U", "-Fn"]);
    let data = stream::query(cmd).map_err(|_| UNAVAILABLE)?;
    let file = format!("/{pid}.sock");
    if !String::from_utf8_lossy(&data)
        .lines()
        .any(|line| line.starts_with("n/") && line.contains("/cc-socks") && line.ends_with(&file))
    {
        return Err(UNAVAILABLE.into());
    }
    Ok(())
}

fn stage(id: &str, text: Option<&str>, command_id: &str) -> std::io::Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join(".claude-plugin"))?;
    fs::create_dir(root.join("hooks"))?;
    fs::write(
        root.join(".claude-plugin/plugin.json"),
        json!({"name":format!("{PREFIX}{command_id}"), "version":"1.0.0"}).to_string(),
    )?;
    fs::write(
        root.join("hooks/hooks.json"),
        r#"{"modules":["./register.js"]}"#,
    )?;
    fs::write(root.join("hooks/register.js"), include_str!("peer.js"))?;
    fs::write(
        root.join("input.json"),
        json!({"id":id,"text":text,"commandId":command_id}).to_string(),
    )?;
    Ok(dir)
}

fn receipt(data: &[u8], command_id: &str) -> Result<()> {
    let report: Value = serde_json::from_slice(data).map_err(|_| UNKNOWN)?;
    if report["is_error"] != false || report["num_turns"] != 0 {
        return Err(UNKNOWN.into());
    }
    // The CLI truncates long plugin names in the result's display prefix.
    let result = report["result"]
        .as_str()
        .and_then(|s| s.split_once(": "))
        .ok_or(UNKNOWN)?
        .1;
    let reply: Value = serde_json::from_str(result).map_err(|_| UNKNOWN)?;
    if reply["commandId"] != command_id {
        return Err(UNKNOWN.into());
    }
    match reply["accepted"].as_bool() {
        Some(true) => Ok(()),
        Some(false) => Err(UNAVAILABLE.into()),
        None => Err(UNKNOWN.into()),
    }
}

/// Only consume structured metadata. The rendered message includes private
/// sender paths and instructions, and could also be imitated in normal text.
/// The caller still matches the id and body against its pending command.
pub(crate) fn parse(record: &Value) -> Option<(&str, &str)> {
    let origin = &record["origin"];
    if record["type"] != "user"
        || record["isMeta"] != true
        || record["isSidechain"] != false
        || origin["kind"] != "peer"
        || origin["verifiedPeerPid"].as_u64()? <= 1
    {
        return None;
    }
    let id = origin["plugin"].as_str()?.strip_prefix(PREFIX)?;
    valid_id(id).ok()?;
    Some((id, origin["body"].as_str()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live_runtime::{Pipe, TIMEOUT};
    use std::{env, time::Instant};

    #[test]
    fn a_command_receipt_requires_the_matching_zero_turn_result() {
        let id = Uuid::new_v4().to_string();
        let reply = json!({"commandId":id,"accepted":true});
        let mut report = json!({"is_error":false,"num_turns":0,"result":format!("live: {reply}")});
        assert!(receipt(report.to_string().as_bytes(), &id).is_ok());
        assert!(receipt(report.to_string().as_bytes(), "other").is_err());
        report["num_turns"] = json!(1);
        assert!(receipt(report.to_string().as_bytes(), &id).is_err());
        report["num_turns"] = json!(0);
        report["result"] = json!(format!(
            "live: {}",
            json!({"commandId":id,"accepted":false})
        ));
        assert!(receipt(report.to_string().as_bytes(), &id).is_err());
    }

    #[test]
    fn only_a_structured_peer_turn_supplies_a_command() {
        let id = Uuid::new_v4().to_string();
        let mut row = json!({"type":"user","isMeta":true,"isSidechain":false,
            "message":{"content":"private wrapper"},
            "origin":{"kind":"peer","plugin":format!("{PREFIX}{id}"),"body":"hello","verifiedPeerPid":1234}});
        assert_eq!(parse(&row), Some((id.as_str(), "hello")));
        row["isSidechain"] = json!(true);
        assert_eq!(parse(&row), None);
        row["isSidechain"] = json!(false);
        row["origin"]["plugin"] = json!("another-plugin");
        assert_eq!(parse(&row), None);
        row["origin"] = Value::Null;
        assert_eq!(parse(&row), None);
    }

    #[test]
    #[ignore = "run with scripts/live-session-probe/peer.mjs"]
    fn open_writer() {
        let cwd = env::current_dir().unwrap().canonicalize().unwrap();
        let root = cwd.parent().unwrap();
        assert_eq!(
            root.parent(),
            Some(Path::new("/tmp").canonicalize().unwrap().as_path())
        );
        let home = root.join("home");
        assert_eq!(crate::db::home().unwrap(), home);
        let config = home.join("stream");
        assert_eq!(env::var_os("CLAUDE_CONFIG_DIR").unwrap(), config);
        let url = env::var("ANTHROPIC_BASE_URL").unwrap();
        let address: std::net::SocketAddr = url.strip_prefix("http://").unwrap().parse().unwrap();
        assert!(address.ip().is_loopback());
        let id = Uuid::new_v4().to_string();
        let command = Uuid::new_v4().to_string();
        let text = "/exit probe-live\nnext line";
        let launch = |id: &str, mode: &str| {
            let mut cmd = stream::command(&cwd).unwrap();
            cmd.env("ANTHROPIC_API_KEY", "local-fixture")
                .env("ANTHROPIC_BASE_URL", &url)
                .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
                .env("CLAUDE_CODE_TMPDIR", env::temp_dir())
                .args([
                    "-p",
                    mode,
                    "--strict-mcp-config",
                    "--verbose",
                    "--input-format",
                    "stream-json",
                    "--output-format",
                    "stream-json",
                    "--include-partial-messages",
                    "--replay-user-messages",
                    "--session-id",
                    id,
                ]);
            Pipe::start(&mut cmd).unwrap()
        };
        let mut owner = launch(&id, "--safe-mode");
        let prompt = |s: &str| {
            owner.write(json!({"type":"user","session_id":id,"uuid":Uuid::new_v4(),
            "origin":{"kind":"human"},"parent_tool_use_id":null,"message":{"role":"user","content":s}})).unwrap()
        };
        let wait = |kind: &str, reply: &str| {
            let end = Instant::now() + TIMEOUT;
            loop {
                let row = owner.receive(end).expect("native event");
                if row["type"] == kind
                    && (row["event"]["delta"]["text"] == reply || row["result"] == reply)
                {
                    assert_eq!(row["session_id"], id);
                    break;
                }
            }
        };
        prompt("probe-native");
        wait("stream_event", "Reply-1 from local fixture.");
        assert!(Peer::attach(&id, &home).is_err());
        let peer = Peer::attach(&id, &cwd).expect("join a running writer");
        assert_eq!(peer.pid, owner.pid());
        assert!(peer.send(text, "invalid").is_err());
        let check_delivery = crate::live::tests::send_peer(&id, &cwd, text, &command);
        println!("release native reply");
        wait("result", "Reply-1 from local fixture.");
        wait("result", "Reply-2 from local fixture.");
        prompt("probe-return");
        wait("result", "Reply-3 from local fixture.");
        peer.verify().unwrap();
        check_delivery();
        owner.stop();
        assert!(peer.verify().is_err());
        let files: Vec<_> = walkdir::WalkDir::new(config.join("projects"))
            .max_depth(2)
            .into_iter()
            .map(|p| p.unwrap().into_path())
            .filter(|p| p.extension().is_some_and(|s| s == "jsonl"))
            .collect();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].file_stem().unwrap(), id.as_str());
        let rows: Vec<Value> = fs::read_to_string(&files[0])
            .unwrap()
            .lines()
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(
            rows.iter().filter_map(parse).collect::<Vec<_>>(),
            vec![(command.as_str(), text)]
        );

        #[cfg(target_os = "macos")]
        {
            // This mode has a registry row but no inbox. Never join it based
            // on the writer's presence alone.
            let private_id = Uuid::new_v4().to_string();
            let private = launch(&private_id, "--bare");
            private.write(json!({"type":"control_request","request_id":"start","request":{"subtype":"initialize"}})).unwrap();
            let end = Instant::now() + TIMEOUT;
            loop {
                let row = private.receive(end).expect("initialize");
                if row["type"] == "control_response" {
                    assert_eq!(row["response"]["subtype"], "success");
                    break;
                }
            }
            assert!(stream::single_writer(&private_id, &cwd).is_ok());
            assert!(Peer::attach(&private_id, &cwd).is_err());
        }
    }
}
