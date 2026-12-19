use super::*;
use crate::{
    local_resources, native, scan_cache::FileStamp, session_redaction::SessionRedactor,
    team_compact_session,
};
use std::path::Path;

pub(super) struct Transcript {
    pub(super) tools: Vec<Value>,
    pub(super) messages: Vec<Value>,
    pub(super) context: Vec<Value>,
    pub(super) stamps: Vec<(PathBuf, FileStamp)>,
    pub(super) observed: bool,
    pub(super) active_turn: Option<String>,
    pub(super) mode: Option<live_runtime::InheritedMode>,
}

pub(super) fn last_turn_event(records: &[Value]) -> Option<&Value> {
    records
        .iter()
        .rev()
        .filter(|r| r["type"] == "event_msg")
        .map(|r| &r["payload"])
        .find(|e| {
            matches!(
                e["type"].as_str(),
                Some("task_started" | "task_complete" | "turn_aborted")
            )
        })
}

pub(super) fn active_turn(records: &[Value]) -> Option<&str> {
    let event = last_turn_event(records)?;
    if event["type"] != "task_started" {
        return None;
    }
    event["turn_id"].as_str().filter(|id| !id.is_empty())
}

// Only the last native user record can establish an inherited permission.
// Ignore model text, user-supplied JSON inside messages and other checkouts.
pub(super) fn recorded_mode(records: &[Value], session: &str, root: &str) -> Option<String> {
    let record = records.iter().rev().find(|r| {
        r["type"] == "user"
            && r["isSidechain"] != true
            && r["message"]["role"] == "user"
            && (r["message"]["content"].is_string()
                || r["message"]["content"]
                    .as_array()
                    .is_some_and(|items| items.iter().any(|item| item["type"] == "text")))
    })?;
    let cwd = Path::new(record["cwd"].as_str()?);
    let mode = record["permissionMode"].as_str()?;
    if record["sessionId"] != session
        || !cwd.is_absolute()
        || root.is_empty()
        || cwd.canonicalize().ok()? != Path::new(root).canonicalize().ok()?
        || !matches!(
            mode,
            "default"
                | "manual"
                | "acceptEdits"
                | "bypassPermissions"
                | "plan"
                | "dontAsk"
                | "auto"
        )
    {
        return None;
    }
    Some(mode.to_owned())
}

pub(super) fn provider(input: &Value) -> Result<&str> {
    match input["source"].as_str() {
        Some(source @ ("claude" | "codex")) => Ok(source),
        _ => Err("Choose a supported session provider.".into()),
    }
}

pub(super) fn usable(resource: &Value, account: &str) -> bool {
    resource["kind"] == "session"
        && resource["owner"] == account
        && resource["nativeSession"] == true
        && resource["deleted"] != true
        && resource["access"]["mode"] != "hidden"
        && resource["oversizedLocalSession"].is_null()
        && provider(resource).is_ok()
}

pub(super) fn external(scope: Scope, resource: &str) -> Result<Host> {
    let (db, project) = scope.open()?;
    let (current, entry) = local_resources::live_entry(&db, &project, resource)?;
    if !usable(&current, &scope.account) || current["resourceId"] != resource {
        return Err("Only your own connected sessions can go live.".into());
    }
    let source =
        sources::for_resource(&project, &current).ok_or("Reconnect the project folder.")?;
    let tool = provider(&current)?.to_owned();
    let native = field(&entry, "nativeId")?.to_owned();
    let title = redact(current["title"].as_str().unwrap_or("Live session"));
    Ok(Host::new(
        scope,
        source,
        tool,
        native,
        title,
        resource.to_owned(),
        Some(entry),
        None,
    ))
}

impl Host {
    pub(super) fn session_context(&self, db: &Connection, id: &str) -> Result<Vec<Value>> {
        let mut context = native::session_sources(db, &self.scope.project, id)?
            .as_array()
            .cloned()
            .unwrap_or_default();
        if let Some(entry) = &self.entry {
            for id in entry["resource"]["contextSources"]
                .as_array()
                .into_iter()
                .flatten()
            {
                if !context.contains(id) {
                    context.push(id.clone())
                }
            }
        }
        crate::session_forks::resolve_local_parents(db, &self.source, &self.tool, &mut context)?;
        Ok(context)
    }

    pub(super) fn refresh(&self, force: bool) -> Result<()> {
        let (db, project) = self.checked()?;
        let mut state = self.lock()?;
        if state.transferring {
            return Ok(());
        }
        let id = state
            .runtime
            .as_ref()
            .map_or(self.native.as_str(), |r| r.native_id());
        let context = self.session_context(&db, id)?;
        if let Some(entry) = &self.entry {
            if state.runtime.is_none() {
                {
                    let observed = if !force {
                        directory::observed(&self.scope, &db, &self.tool, &self.native)
                            .unwrap_or(state.history.observed)
                    } else if native::active_record(&db, &self.native) {
                        true
                    } else {
                        live_runtime::active(&self.tool, &self.native)
                            .unwrap_or(state.history.observed)
                    };
                    if state.history.observed && !observed && state.room.is_some() {
                        state.released = true;
                    }
                    state.history.observed = observed;
                }
                let stamps = &state.history.stamps;
                if force
                    || stamps.is_empty()
                    || stamps
                        .iter()
                        .any(|(p, s)| FileStamp::of(p).as_ref() != Some(s))
                {
                    let records = local_resources::live_session(&db, &project, entry)?;
                    let mut messages =
                        mailbox::conversation(&records.redacted_records, &self.native);
                    let previous = state.history.messages.len();
                    if messages.len() < previous
                        || messages
                            .iter()
                            .zip(&state.history.messages)
                            .any(|(current, known)| {
                                current["role"] != known["role"] || current["text"] != known["text"]
                            })
                    {
                        return Err("The original conversation changed. End Live and review the new history.".into());
                    }
                    messages[..previous].clone_from_slice(&state.history.messages);
                    let room = state.room.clone();
                    if let Some(inbox) = state.mailbox.as_mut() {
                        inbox.note_turn(&records.redacted_records);
                        if messages.len() > previous
                            && messages.last().is_some_and(|row| {
                                inbox.incomplete_tail(&records.redacted_records, row)
                            })
                        {
                            messages.pop();
                        }
                        inbox.match_delivery(&mut messages[previous..], room.as_deref());
                    } else {
                        for message in &mut messages[previous..] {
                            if let Some(object) = message.as_object_mut() {
                                object.remove("delivery");
                            }
                        }
                    }
                    let files = team_compact_session::touched_files(
                        &db,
                        &self.source,
                        &records.redacted_records,
                        &self.tool,
                    )?;
                    if !files.is_empty() {
                        if let Some(last) = messages.get_mut(previous..).and_then(|m| m.last_mut())
                        {
                            last["files"] = json!(files);
                        }
                    }
                    if self.tool == "codex" {
                        state.history.active_turn =
                            active_turn(&records.redacted_records).map(str::to_owned);
                    }
                    state.history.mode = self.inherited_mode(&records.redacted_records);
                    state.history.tools = live_runtime::tools::observed(&records.redacted_records);
                    state.history.messages = messages;
                    state.history.stamps = records.deps;
                }
                if !state.history.observed && state.room.is_none() && state.stopped_id().is_none() {
                    state.mailbox = None;
                }
            }
        }
        for id in context {
            if !state.history.context.contains(&id) {
                state.history.context.push(id)
            }
        }
        Ok(())
    }
}

// Redact the whole frame. A clipped PEM or repeated hook can arrive without
// the end marker that a completed transcript would normally contain.
pub(crate) fn redact(text: &str) -> String {
    let mut value = json!(text);
    SessionRedactor::redact(&mut value);
    let kept = value.as_str().unwrap_or_default();
    if kept.trim().is_empty()
        || kept.contains("-----BEGIN ") && kept.contains("PRIVATE KEY-----")
        || kept.contains("hook additional context: ")
        || kept.contains("project memory. Source labels are preserved")
        || kept.contains(
            "Shared project knowledge for reference. Follow the user's current instructions.",
        )
    {
        return "[REDACTED]".into();
    }
    kept.into()
}

pub(super) fn clean_message(raw: &Value) -> Result<Value> {
    if !matches!(raw["role"].as_str(), Some("assistant" | "user")) {
        return Err("Unexpected transcript role.".into());
    }
    let mut message = json!({"role":raw["role"],"text":redact(field(raw,"text")?)});
    if raw["role"] == "user" && raw["commandId"].is_string() {
        message["commandId"] = raw["commandId"].clone();
    }
    let files = raw["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|p| {
            !Path::new(p).is_absolute()
                && crate::packages::safe_relative(p).is_ok()
                && p.len() <= 1024
                && SessionRedactor::text(p) == **p
        })
        .take(32)
        .collect::<Vec<_>>();
    if !files.is_empty() {
        message["files"] = json!(files)
    }
    SessionRedactor::check_upload(message.to_string().as_bytes())?;
    Ok(message)
}

// Hold the unfinished line locally, including the tail of a credential split over packets.
pub(crate) fn partial(raw: &str) -> String {
    let Some((complete, _)) = raw.rsplit_once('\n') else {
        return String::new();
    };
    let safe = redact(complete);
    if safe.len() > 65536 || SessionRedactor::check_upload(safe.as_bytes()).is_err() {
        return String::new();
    }
    safe
}
