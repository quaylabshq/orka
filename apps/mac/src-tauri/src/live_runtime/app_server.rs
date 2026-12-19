use super::{
    approvals, json, pipe, Connection, Images, Pipe, Protocol, Result, Session, Uuid, Value,
    MISMATCH,
};
use crate::native;
use std::{fs::OpenOptions, io::ErrorKind, path::Path};

#[cfg(target_os = "macos")]
mod desktop;
#[cfg(target_os = "macos")]
pub(crate) use desktop::desktop_endpoint;
mod external_queue;
pub(crate) use external_queue::ExternalQueue;
mod shared;
pub(super) use shared::join;

// Native commands and file edits stay under the provider's own policy.
// Unrelated desktop integrations do not join a shared conversation.
const DISABLED: &[&str] = &["hooks", "plugins", "apps", "computer_use"];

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

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Access {
    pub(super) label: String,
    sandbox: &'static str,
    approval: String,
    reviewer: String,
}

/// A fork may otherwise pick up a more permissive *current* user default.
/// Trust native turn metadata from this checkout only, never quoted messages.
pub(crate) fn recorded_sandbox(
    records: &[Value],
    native: &str,
    cwd: &Path,
) -> Option<super::InheritedMode> {
    let meta = records
        .first()
        .filter(|row| row["type"] == "session_meta")?;
    if meta["payload"]["id"] != native {
        return None;
    }
    let index = records.iter().rposition(|r| r["type"] == "turn_context")?;
    let context = &records[index]["payload"];
    if !same_path(&context["cwd"], cwd) {
        return None;
    }
    // A later native update can replace the turn's settings while idle.
    for record in &records[index + 1..] {
        let event = &record["payload"];
        if record["type"] == "event_msg" && event["type"] == "thread_settings_applied" {
            let settings = &event["thread_settings"];
            if event["thread_id"] != native
                || settings["permission_profile"] != context["permission_profile"]
                || settings["approval_policy"] != context["approval_policy"]
                || settings["approvals_reviewer"] != context["approvals_reviewer"]
                || settings["cwd"] != context["cwd"]
            {
                return None;
            }
        }
    }
    let sandbox = &context["sandbox_policy"];
    let kind = match sandbox["type"].as_str()? {
        "read-only" => "readOnly",
        "workspace-write"
            if sandbox["exclude_tmpdir_env_var"] != true
                && sandbox["exclude_slash_tmp"] != true =>
        {
            "workspaceWrite"
        }
        "danger-full-access" if context["permission_profile"]["type"] == "disabled" => {
            "dangerFullAccess"
        }
        _ => return None,
    };
    if !context["approval_policy"].is_string() {
        return None;
    }
    let label = mode(&json!({
        "sandbox":{"type":kind},
        "approvalPolicy":context["approval_policy"],
        "approvalsReviewer":context["approvals_reviewer"]
    }))
    .ok()?;
    Some(super::InheritedMode::Server(Access {
        label,
        sandbox: match kind {
            "readOnly" => "read-only",
            "workspaceWrite" => "workspace-write",
            "dangerFullAccess" => "danger-full-access",
            _ => return None,
        },
        approval: context["approval_policy"].as_str()?.into(),
        reviewer: context["approvals_reviewer"].as_str()?.into(),
    }))
}

fn within_review(result: &Value, expected: &str) -> bool {
    // Compare the complete reviewed access, approval policy and reviewer.
    // An inherited workspace may not add other writable roots or networking.
    if mode(result).as_deref() != Ok(expected) {
        return false;
    }
    let sandbox = &result["sandbox"];
    match sandbox["type"].as_str() {
        Some("readOnly") => sandbox["networkAccess"] == false,
        Some("workspaceWrite") => {
            sandbox["networkAccess"] == false
                && sandbox["writableRoots"]
                    .as_array()
                    .is_some_and(Vec::is_empty)
        }
        Some("dangerFullAccess") => true,
        _ => false,
    }
}

pub(super) fn account_mode(account: &Value) -> &'static str {
    match account["account"]["type"].as_str() {
        Some("apiKey") => "API key",
        Some("chatgpt") => "Subscription",
        Some(_) => "Managed",
        None if account["requiresOpenaiAuth"] == false => "Local",
        None => "Unknown",
    }
}

fn auth_fingerprint(account: &Value) -> String {
    // Keep account identity out of snapshots, messages and diagnostics.
    crate::db::digest(
        json!([
            account["userId"],
            account["account"],
            account["requiresOpenaiAuth"]
        ])
        .to_string()
        .as_bytes(),
    )
}

fn policy(settings: &Value, sandbox: &Value) -> Value {
    json!({
        "sandbox":sandbox, "approval":settings["approvalPolicy"],
        "reviewer":settings["approvalsReviewer"], "profile":settings["activePermissionProfile"],
        "provider":settings["modelProvider"],
    })
}

fn mode(settings: &Value) -> Result<String> {
    let sandbox = settings
        .get("sandbox")
        .unwrap_or(&settings["sandboxPolicy"]);
    let access = match sandbox["type"].as_str() {
        Some("readOnly") => "Read only",
        Some("workspaceWrite")
            if matches!(
                settings["approvalsReviewer"].as_str(),
                Some("auto_review" | "guardian_subagent")
            ) =>
        {
            "Auto mode"
        }
        Some("workspaceWrite") => "Default",
        Some("dangerFullAccess") => "Full access",
        Some("externalSandbox") => "External sandbox",
        _ => return Err(MISMATCH.into()),
    };
    let approval = match settings["approvalPolicy"].as_str() {
        Some("never") => "Never ask",
        Some("on-request") => "Ask when needed",
        Some("untrusted") => "Ask for untrusted commands",
        None if settings["approvalPolicy"]["granular"].is_object() => "Custom approvals",
        _ => return Err(MISMATCH.into()),
    };
    let reviewer = match settings["approvalsReviewer"].as_str() {
        Some("user") => "",
        Some("auto_review" | "guardian_subagent") => " · Automatic review",
        _ => return Err(MISMATCH.into()),
    };
    Ok(format!("{access} · {approval}{reviewer}"))
}

fn handshake(session: Session, pipe: Pipe, home: &Path) -> Result<Connection> {
    let mut c = Connection { pipe, session };
    let init = rpc(
        &mut c,
        "initialize",
        json!({
            "clientInfo":{"name":"orka","version":env!("CARGO_PKG_VERSION")},
            "capabilities":{"experimentalApi":true}
        }),
    )?;
    if !same_path(&init["codexHome"], home) {
        return Err(MISMATCH.into());
    }
    c.write(json!({"method":"initialized"}))?;
    Ok(c)
}

fn initialize(session: Session, pipe: Pipe, home: &Path) -> Result<Connection> {
    let mut c = handshake(session, pipe, home)?;
    // Request display names alongside the handshake without blocking startup.
    let id = Uuid::new_v4().to_string();
    if c.pipe
        .write(json!({"id":id,"method":"model/list","params":{"limit":100}}))
        .is_ok()
    {
        c.session.model_request = Some(id);
    }
    Ok(c)
}

fn read_account(c: &mut Connection) -> Result<Value> {
    let account = rpc(c, "account/read", json!({"refreshToken":false}))?;
    if account["requiresOpenaiAuth"] == true && account["account"].is_null() {
        return Err("Sign in to the local agent before starting a session.".into());
    }
    Ok(account)
}

fn bind_settings(session: &mut Session, result: &Value, account: &Value) -> Result<()> {
    session.model = result["model"].as_str().unwrap_or_default().into();
    session.effort = result["reasoningEffort"]
        .as_str()
        .unwrap_or_default()
        .into();
    session.permission_mode = mode(result)?;
    session.policy = policy(result, &result["sandbox"]);
    session.account_mode = account_mode(account);
    session.auth = auth_fingerprint(account);
    Ok(())
}

fn checked_servers(session: &Session, effective: &Value) -> Result<Value> {
    let config = &effective["config"];
    // A repository file can be modified during a turn. It must never select
    // a broader permission profile for the next hosted conversation.
    let origins = effective["origins"].as_object().ok_or(MISMATCH)?;
    if origins.iter().any(|(key, origin)| {
        origin["name"]["type"] == "project"
            && matches!(
                key.split('.').next().unwrap_or_default(),
                "approval_policy"
                    | "approvals_reviewer"
                    | "sandbox_mode"
                    | "sandbox_workspace_write"
                    | "permissions"
                    | "default_permissions"
            )
    }) {
        return Err("Choose the agent permission mode in your own local settings first.".into());
    }
    if DISABLED
        .iter()
        .any(|name| config["features"][name] != false)
    {
        return Err(MISMATCH.into());
    }
    // Config merges maps. An empty map does not disable inherited servers.
    let mut servers = json!({});
    if let Some(installed) = config["mcp_servers"].as_object() {
        if session.integrations
            && origins.iter().any(|(key, origin)| {
                key.split('.').next() == Some("mcp_servers") && origin["name"]["type"] == "project"
            })
        {
            return Err("Only user-configured integrations are available in Live.".into());
        }
        for name in installed.keys().filter(|_| !session.integrations) {
            servers[name] = json!({"enabled":false});
        }
    }
    Ok(servers)
}

fn private_pipe(root: &Path, home: &Path) -> Result<Pipe> {
    let mut cmd = pipe::command("codex", root)?;
    cmd.env("CODEX_HOME", home)
        .args(["app-server", "--stdio", "-c", "notify=[]"]);
    for feature in DISABLED {
        cmd.args(["--disable", feature]);
    }
    Pipe::start(&mut cmd)
}

pub(super) fn open(
    session: Session,
    parent: Option<(&str, Option<&Access>)>,
) -> Result<Connection> {
    let home = native::codex_home()?;
    let pipe = private_pipe(&session.root, &home)?;
    let mut c = initialize(session, pipe, &home)?;
    let cwd = c.session.root.clone();
    let effective = rpc(&mut c, "config/read", json!({"cwd":cwd}))?;
    let servers = checked_servers(&c.session, &effective)?;
    let account = read_account(&mut c)?;
    // Resume restores the original one-off policy. For a continuation pin
    // the reviewed sandbox and defer all model work until explicit input.
    let mut params = json!({"cwd":cwd, "config":{"mcp_servers":servers}});
    let mut source_provider = None;
    let method = if let Some((original, reviewed)) = parent {
        let source = rpc(
            &mut c,
            "thread/read",
            json!({"threadId":original,"includeTurns":false}),
        )?;
        if source["thread"]["id"] != original || !same_path(&source["thread"]["cwd"], &cwd) {
            return Err(MISMATCH.into());
        }
        source_provider = source["thread"]["modelProvider"]
            .as_str()
            .map(str::to_owned);
        if let Some(model) = super::preferences::label(&source["thread"]["model"]) {
            params["model"] = json!(model);
        }
        if let Some(effort) = super::preferences::label(&source["thread"]["reasoningEffort"]) {
            params["config"]["model_reasoning_effort"] = json!(effort);
        }
        params["threadId"] = json!(original);
        params["runtimeWorkspaceRoots"] = json!([cwd]);
        params["excludeTurns"] = json!(true);
        params["deferGoalContinuation"] = json!(true);
        params["sandbox"] = json!(reviewed.map_or("read-only", |access| access.sandbox));
        params["approvalPolicy"] =
            json!(reviewed.map_or("on-request", |access| access.approval.as_str()));
        params["approvalsReviewer"] =
            json!(reviewed.map_or("user", |access| access.reviewer.as_str()));
        "thread/fork"
    } else if c.session.id.is_empty() {
        // Only probe a second connection before starting a new thread. An
        // ambiguous start response must never trigger a second start.
        if let Ok(shared) = shared::compatible(&c.session, &home, &effective, &account) {
            c = shared;
            params["config"]["notify"] = json!([]);
            for name in DISABLED {
                params["config"]["features"][name] = json!(false);
            }
        }
        "thread/start"
    } else {
        params["threadId"] = json!(c.session.id);
        params["excludeTurns"] = json!(true);
        "thread/resume"
    };
    let result = rpc(&mut c, method, params)?;
    let thread = &result["thread"];
    let id = thread["id"].as_str().ok_or(MISMATCH)?;
    if let Some((original, reviewed)) = parent {
        super::valid_id(id)?;
        if thread["forkedFromId"] != original
            || id == original
            || source_provider.is_some_and(|provider| result["modelProvider"] != provider)
            || !within_review(
                &result,
                reviewed.map_or("Read only · Ask when needed", |access| {
                    access.label.as_str()
                }),
            )
            || !active(id)?
        {
            return Err(MISMATCH.into());
        }
    }
    if !same_path(&thread["cwd"], &cwd)
        || (!c.session.id.is_empty() && c.session.id != id)
        || thread["status"]["type"] != "idle"
    {
        return Err(MISMATCH.into());
    }
    c.session.id = id.into();
    bind_settings(&mut c.session, &result, &account)?;
    if c.session.joined {
        super::valid_id(id)?;
        shared::check_start(&c.session, &result)?;
        verify(&mut c)?;
    }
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
    if !active(&c.session.id)? {
        return Err(MISMATCH.into());
    }
    let account = read_account(c)?;
    if auth_fingerprint(&account) != c.session.auth {
        return Err(MISMATCH.into());
    }
    Ok(())
}

fn enqueue(c: &mut Connection, text: &str, id: &str, images: &Images) -> Result<Value> {
    let input = json!({
        "threadId":c.session.id, "clientUserMessageId":id, "input":images.content(Protocol::Server, text)
    });
    let mut reply = rpc(c, "thread/queue/add", input)?;
    let queued = reply["queuedSubmission"].take();
    if queued["clientUserMessageId"] != id
        || !images.matches(Protocol::Server, text, &queued["input"])
    {
        return Err(MISMATCH.into());
    }
    Ok(queued)
}

// Stop pauses automatic delivery on the shared server. An explicit new
// message can resume the queue, but never jump ahead of an older submission.
fn send_shared(c: &mut Connection, text: &str, id: &str, images: &Images) -> Result<()> {
    let queued = enqueue(c, text, id, images)?;
    if c.session.pending.is_none() || c.session.turn.is_some() {
        return Ok(());
    }
    let params = json!({"threadId":c.session.id,"limit":1});
    let page = rpc(c, "thread/queue/list", params)?;
    if c.session.pending.is_some()
        && c.session.turn.is_none()
        && page["nextCursor"].is_null()
        && page["data"]
            .as_array()
            .is_some_and(|rows| rows.as_slice() == std::slice::from_ref(&queued))
    {
        let submission = queued["id"].as_str().ok_or(MISMATCH)?;
        super::valid_id(submission)?;
        let start = json!({"threadId":c.session.id,"queuedSubmissionId":submission});
        // The server rejects this if another turn won the race or consumed
        // this exact entry. The matching input echo still decides delivery.
        if rpc(c, "thread/queue/start", start).is_err() {
            c.drain()?;
        }
    }
    Ok(())
}

pub(super) fn send(
    c: &mut Connection,
    text: &str,
    id: &str,
    target: Option<&str>,
    images: &Images,
) -> Result<()> {
    if c.session.joined && target.is_none() {
        // turn/start can implicitly steer if another client wins the race.
        // The native queue starts immediately when idle and otherwise waits.
        return send_shared(c, text, id, images);
    }
    let mut input = json!({
        "threadId":c.session.id, "clientUserMessageId":id, "input":images.content(Protocol::Server, text)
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

fn tool(s: &mut Session, item: &Value, completed: bool) {
    match item["type"].as_str() {
        Some("commandExecution") => {
            s.activity = "Running a command";
            for action in item["commandActions"].as_array().into_iter().flatten() {
                s.activity = match action["type"].as_str() {
                    Some("read") => "Reading a file",
                    Some("listFiles" | "search") => "Searching files",
                    _ => "Running a command",
                };
                if completed && item["status"] == "completed" && action["type"] == "read" {
                    s.note_file(&action["path"]);
                }
            }
        }
        Some("fileChange") => {
            s.activity = "Editing files";
            if !completed {
                if let Some(id) = item["id"].as_str() {
                    s.patch = Some((id.into(), item["changes"].clone()));
                }
            } else {
                s.patch = None;
                if item["status"] == "completed" {
                    for change in item["changes"].as_array().into_iter().flatten() {
                        s.note_file(&change["path"]);
                        s.note_file(&change["kind"]["move_path"]);
                    }
                }
            }
        }
        Some("functionCallOutput" | "subAgentActivity" | "sleep") => s.activity = "Using a tool",
        Some("webSearch") => s.activity = "Searching the web",
        Some("imageView") => s.activity = "Viewing an image",
        Some("mcpToolCall" | "dynamicToolCall" | "collabAgentToolCall" | "imageGeneration") => {
            s.activity = "Using a tool"
        }
        _ => return,
    }
    s.tools.server(item, s.messages.len(), completed);
    if completed {
        s.activity = "";
    }
}

pub(super) fn event(s: &mut Session, v: &Value) -> Result<Option<Value>> {
    let Some(method) = v["method"].as_str() else {
        if s.model_request.as_ref().is_some_and(|id| v["id"] == *id) {
            s.model_request = None;
            if s.models.is_empty() {
                s.models = super::preferences::server_models(&v["result"]);
            }
        }
        return Ok(None);
    };
    let p = &v["params"];
    if method == "account/updated" && !s.auth.is_empty() {
        let same_mode = matches!(
            (s.account_mode, p["authMode"].as_str()),
            ("Subscription", Some("chatgpt" | "chatgptAuthTokens"))
                | ("API key", Some("apikey"))
                | ("Local", None)
        );
        if !same_mode {
            return Err(MISMATCH.into());
        }
    }
    let in_turn =
        p["threadId"] == s.id && s.turn.as_deref().is_some_and(|turn| p["turnId"] == turn);
    if !v["id"].is_null() {
        if in_turn {
            let automatic = approvals::server(s, method, &v["id"], p);
            // On a shared connection another client can handle requests we
            // cannot present safely. Never decline on behalf of that client.
            return Ok(automatic.filter(|_| !s.joined));
        }
        if s.joined {
            return Ok(None);
        }
        return Ok(Some(
            json!({"id":v["id"],"error":{"code":-32601,"message":"Unknown turn"}}),
        ));
    }
    if p["threadId"] != s.id {
        return Ok(None);
    }
    match method {
        "turn/started" => {
            let turn = p["turn"]["id"].as_str().ok_or(MISMATCH)?;
            if (!s.joined && s.pending.is_none()) || s.turn.as_deref().is_some_and(|id| id != turn)
            {
                return Err(MISMATCH.into());
            }
            s.turn = Some(turn.into());
        }
        "thread/settings/updated" => {
            let settings = &p["threadSettings"];
            if !same_path(&settings["cwd"], &s.root)
                || (s.joined && !shared::local_environment(settings, &s.root))
                || (s.awaiting_policy
                    && settings["collaborationMode"]["mode"]
                        != if s.plan { "plan" } else { "default" })
                || policy(settings, &settings["sandboxPolicy"]) != s.policy
            {
                return Err(MISMATCH.into());
            }
            if s.joined {
                shared::sync_plan(s, settings)?;
            }
            s.awaiting_policy = false;
            s.resolve_model(&settings["model"], None);
            if let Some(effort) = super::preferences::label(&settings["effort"]) {
                s.effort = effort.into();
            } else if settings.get("effort").is_some() {
                s.effort.clear();
            }
        }
        "item/agentMessage/delta" | "item/plan/delta" if in_turn => {
            if let Some(delta) = p["delta"].as_str() {
                s.activity = "";
                s.partial.push_str(delta);
            }
        }
        "item/commandExecution/outputDelta"
        | "item/fileChange/outputDelta"
        | "item/mcpToolCall/progress"
            if in_turn =>
        {
            s.tools.delta(p)
        }
        "item/fileChange/patchUpdated" if in_turn => {
            s.tools.server(
                &json!({"id":p["itemId"],"type":"fileChange","changes":p["changes"]}),
                s.messages.len(),
                false,
            );
            if let Some(id) = p["itemId"].as_str() {
                // Never honor an approval for a different revision of a patch.
                if !s.approvals.is_empty()
                    && s.patch
                        .as_ref()
                        .is_some_and(|(item, changes)| item == id && *changes != p["changes"])
                {
                    return Err(MISMATCH.into());
                }
                s.patch = Some((id.into(), p["changes"].clone()));
            }
        }
        "item/started" if in_turn => tool(s, &p["item"], false),
        "item/completed" if in_turn => {
            let item = &p["item"];
            match item["type"].as_str() {
                Some("userMessage") => {
                    let id = item["clientId"].as_str();
                    if s.joined && s.pending.as_ref().is_none_or(|p| Some(p.id.as_str()) != id) {
                        shared::native_input(s, item);
                    } else {
                        s.record_input(id.ok_or(MISMATCH)?, &item["content"])?;
                    }
                }
                Some("agentMessage" | "plan") => {
                    s.assistant(item["text"].as_str().unwrap_or_default())
                }
                _ => tool(s, item, true),
            }
        }
        "turn/completed" if s.turn.as_deref() == p["turn"]["id"].as_str() => {
            s.complete(p["turn"]["status"] == "failed");
        }
        "serverRequest/resolved" => s.withdraw(&p["requestId"]),
        "mcpServer/startupStatus/updated" if s.integrations => (),
        "thread/status/changed" if s.joined && p["status"]["type"] == "notLoaded" => {
            return Err(MISMATCH.into())
        }
        "thread/closed" | "mcpServer/startupStatus/updated" => return Err(MISMATCH.into()),
        _ => (),
    }
    Ok(None)
}
