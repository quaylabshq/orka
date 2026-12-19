//! Join a loaded thread on the existing writer. The original client retains
//! its own subscription, permissions, pending requests and running turn.
use super::*;
use crate::session_redaction::SessionRedactor;
use orka_sync::session_dialogue::{message, readable, View};

fn local_roots(roots: &Value, root: &Path) -> bool {
    roots
        .as_array()
        .is_some_and(|paths| paths.len() == 1 && same_path(&paths[0], root))
}

pub(super) fn local_environment(settings: &Value, root: &Path) -> bool {
    let Some([env]) = settings["environments"].as_array().map(Vec::as_slice) else {
        return false;
    };
    env["environmentId"] == "local"
        && same_path(&env["cwd"], root)
        && local_roots(&env["runtimeWorkspaceRoots"], root)
}

fn matches_thread(s: &Session, thread: &Value) -> bool {
    thread["id"] == s.id
        && thread["canAcceptDirectInput"] == true
        && thread["ephemeral"] == false
        && matches!(thread["status"]["type"].as_str(), Some("idle" | "active"))
        && same_path(&thread["cwd"], &s.root)
        && local_environment(thread, &s.root)
}

pub(super) fn sync_plan(s: &mut Session, settings: &Value) -> Result<()> {
    s.plan = settings["collaborationMode"]["mode"] == "plan";
    let label = mode(settings)?;
    s.permission_mode = if s.plan {
        format!("Plan mode · {label}")
    } else {
        label
    };
    Ok(())
}

// The saved prefix belongs to the host. Restore only in-flight work, so that
// a pending approval or partially streamed answer survives a mid-turn join.
fn restore_turn(s: &mut Session, result: &Value) -> Result<()> {
    let turn = &result["initialTurnsPage"]["data"][0];
    let active = result["thread"]["status"]["type"] == "active";
    if active != (turn["status"] == "inProgress") {
        return Err(MISMATCH.into());
    }
    if !active {
        return Ok(());
    }
    let id = turn["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .ok_or(MISMATCH)?;
    s.turn = Some(id.to_owned());
    for item in turn["items"].as_array().ok_or(MISMATCH)? {
        if !item["completedAtMs"].is_null() {
            continue;
        }
        match item["type"].as_str() {
            Some("agentMessage" | "plan") if item["startedAtMs"].is_number() => {
                let text = item["text"]
                    .as_str()
                    .filter(|t| t.len() <= 1024 * 1024)
                    .ok_or(MISMATCH)?;
                s.partial = text.into();
            }
            _ if item["status"] == "inProgress" => tool(s, item, false),
            _ => {}
        }
    }
    Ok(())
}

// Use the private launcher's effective settings as the baseline, including
// account, disabled integrations and notifications. A standard daemon with
// additional features enabled stays out of newly created conversations.
pub(super) fn compatible(
    template: &Session,
    home: &Path,
    baseline: &Value,
    account: &Value,
) -> Result<Connection> {
    let mut s = Session::new(Protocol::Server, template.root.clone(), None);
    s.joined = true;
    s.integrations = template.integrations;
    let mut c = initialize(s, Pipe::shared(home)?, home)?;
    let effective = rpc(&mut c, "config/read", json!({"cwd":template.root}))?;
    if effective["config"] != baseline["config"]
        || !effective["config"]["notify"]
            .as_array()
            .is_some_and(Vec::is_empty)
    {
        return Err(MISMATCH.into());
    }
    checked_servers(&c.session, &effective)?;
    if auth_fingerprint(&read_account(&mut c)?) != auth_fingerprint(account)
        || !matches!(account_mode(account), "Local" | "Subscription")
    {
        return Err(MISMATCH.into());
    }
    Ok(c)
}

pub(super) fn check_start(s: &Session, result: &Value) -> Result<()> {
    if !matches_thread(s, &result["thread"])
        || !same_path(&result["cwd"], &s.root)
        || !local_roots(&result["runtimeWorkspaceRoots"], &s.root)
    {
        return Err(MISMATCH.into());
    }
    Ok(())
}

pub(in crate::live_runtime) fn join(
    session: Session,
    reviewed: Option<&Access>,
) -> Result<Connection> {
    let home = native::codex_home()?;
    let id = session.id.clone();
    super::super::valid_id(&id)?;
    if !session.joined || !active(&id)? {
        return Err(MISMATCH.into());
    }
    let mut c = initialize(session, Pipe::shared(&home)?, &home)?;
    let account = read_account(&mut c)?;
    if account_mode(&account) == "Unknown" {
        return Err(MISMATCH.into());
    }
    // A second server may see the same transcript on disk. Only the server
    // with this exact thread loaded can reconnect the original conversation.
    let loaded = rpc(&mut c, "thread/loaded/list", json!({}))?;
    if !loaded["data"]
        .as_array()
        .is_some_and(|ids| ids.iter().any(|value| value == id.as_str()))
    {
        return Err(MISMATCH.into());
    }
    let current = rpc(
        &mut c,
        "thread/read",
        json!({"threadId":id,"includeTurns":false}),
    )?;
    let before = &current["thread"];
    if !matches_thread(&c.session, before) || !before["modelProvider"].is_string() || !active(&id)?
    {
        return Err(MISMATCH.into());
    }
    // Never pass cwd, permission, config, model or history overrides here.
    let result = rpc(
        &mut c,
        "thread/resume",
        json!({
            "threadId":id, "excludeTurns":true,
            "initialTurnsPage":{"limit":1,"sortDirection":"desc","itemsView":"full"}
        }),
    )?;
    let thread = &result["thread"];
    check_start(&c.session, &result)?;
    if thread["modelProvider"] != before["modelProvider"]
        || result["modelProvider"] != before["modelProvider"]
        || thread["path"] != before["path"]
        || !within_review(
            &result,
            reviewed.map_or("Read only · Ask when needed", |a| &a.label),
        )
    {
        return Err(MISMATCH.into());
    }
    bind_settings(&mut c.session, &result, &account)?;
    sync_plan(&mut c.session, &result)?;
    restore_turn(&mut c.session, &result)?;
    verify(&mut c)?;
    Ok(c)
}

// Messages from another surface are plain transcript entries. A provider
// clientId must never become attribution for someone else's queued message.
pub(super) fn native_input(s: &mut Session, item: &Value) {
    let record = json!({"type":"event_msg","payload":{"type":"item_completed","item":item}});
    if let Some(("user", text)) = message(&record, View::Dialogue).and_then(|(m, _)| readable(m)) {
        s.messages
            .push(json!({"role":"user","text":SessionRedactor::text(&text)}));
        s.error = None;
        s.activity = "";
        s.partial.clear();
    }
}

#[cfg(test)]
mod tests;

#[cfg(all(test, unix))]
mod exercise;
