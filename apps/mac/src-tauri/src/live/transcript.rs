use super::*;
use crate::{
    local_resources, native, scan_cache::FileStamp, session_presentation,
    session_redaction::SessionRedactor, team_compact_session,
};
use std::path::Path;

pub(super) struct Transcript {
    pub(super) tools: Vec<Value>,
    pub(super) messages: Vec<Value>,
    pub(super) context: Vec<Value>,
    pub(super) stamps: Vec<(PathBuf, FileStamp)>,
    pub(super) observed: bool,
    pub(super) mode: Option<String>,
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

fn usable(resource: &Value, account: &str) -> bool {
    resource["kind"] == "session"
        && resource["owner"] == account
        && resource["nativeSession"] == true
        && resource["deleted"] != true
        && resource["access"]["mode"] != "hidden"
        && resource["oversizedLocalSession"].is_null()
        && provider(resource).is_ok()
}

pub(super) async fn discover(scope: Scope, refresh: bool) -> Result<Value> {
    let catalog = local_resources::local_resource_catalog(
        scope.project.clone(),
        "session".into(),
        scope.account.clone(),
        scope.origin.clone(),
        Some(refresh),
    )
    .await?;
    blocking(move || {
        let (db, _) = scope.open()?;
        let local = hosts()?.values().filter(|h| h.scope == scope)
            .cloned().collect::<Vec<_>>();
        let mut sessions = Vec::new();
        let rows = db::rows(&db,
            "SELECT json_object('id',id,'native',json_extract(value,'$.nativeId'))
             FROM local_resources WHERE project=? AND json_extract(value,'$.resource.kind')='session'",
            &[&scope.project])?;
        let ids: HashMap<_,_> = rows.iter()
            .filter_map(|e| Some((e["id"].as_str()?,e["native"].as_str()?))).collect();
        let active = db::rows(&db,
            "SELECT json_object('id',native_id) FROM active WHERE json_extract(value,'$.project')=?",
            &[&scope.project])?;
        let mut registry=None;
        for r in catalog["resources"].as_array().into_iter().flatten().filter(|r| usable(r, &scope.account)) {
            let id = field(r, "resourceId")?;
            let Some(&native) = ids.get(id) else {continue};
            if local.iter().any(|h| h.native == native && h.tool == r["source"]) {continue;}
            let observed=active.iter().any(|row|row["id"]==native) && native::active_record(&db,native)
                || if r["source"]=="claude" {
                    registry.get_or_insert_with(||live_runtime::registered_sessions().unwrap_or_default()).contains(native)
                }else{
                    live_runtime::active(provider(r)?,native).unwrap_or(false)
                };
            if !observed { continue; }
            sessions.push(json!({"resourceId":id,"source":r["source"],"title":r["title"],
                "updatedAt":r["updatedAt"],"observed":observed}));
        }
        let open = local.iter().map(|h| {
            let mut entry = h.summary()?;
            if h.lock()?.runtime.is_none() {
                let observed = native::active_record(&db,&h.native) || live_runtime::active(&h.tool,&h.native).unwrap_or(false);
                entry["running"]=json!(observed);
            }
            Ok(entry)
        }).collect::<Result<Vec<_>>>()?;
        Ok(json!({"sessions":sessions,"open":open,"errors":catalog["errors"],"refreshPending":catalog["refreshPending"]}))
    }).await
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
    let host = Host::new(
        scope,
        source,
        tool,
        native,
        title,
        resource.to_owned(),
        Some(entry),
        None,
    );
    host.refresh(true)?;
    Ok(host)
}

impl Host {
    pub(super) fn refresh(&self, force: bool) -> Result<()> {
        let (db, project) = self.checked()?;
        let mut state = self.lock()?;
        let mut context = native::session_sources(&db, &self.scope.project, &self.native)?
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
            if state.runtime.is_none() {
                {
                    let observed = if native::active_record(&db, &self.native) {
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
                        session_presentation::conversation_messages(&records.redacted_records)
                            .into_iter()
                            .map(|m| json!({"role":m.role,"text":redact(&m.text)}))
                            .collect::<Vec<_>>();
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
                    if self.tool == "claude" {
                        state.history.mode = recorded_mode(
                            &records.redacted_records,
                            &self.native,
                            self.source["path"].as_str().unwrap_or_default(),
                        );
                    }
                    state.history.tools = live_runtime::tools::observed(&records.redacted_records);
                    state.history.messages = messages;
                    state.history.stamps = records.deps;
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

    pub(super) fn takeover(&self, review: &str) -> Result<()> {
        self.refresh(true)?;
        let (db, _) = self.checked()?;
        let entry = self.entry.as_ref().ok_or("Already controlled here.")?;
        let mut state = self.lock()?;
        if state.runtime.is_some() || Review::issue(&self.id, &state, &state.preview()?)? != review
        {
            return Err("The session changed. Review it before moving control.".into());
        }
        let paths = state
            .history
            .stamps
            .iter()
            .map(|(p, _)| p.clone())
            .collect::<Vec<_>>();
        if paths.is_empty()
            || native::active_for_resume(&db, &self.native, &self.tool, &paths)
            || live_runtime::active(&self.tool, &self.native)?
        {
            return Err("Close the original session first, then try moving control again.".into());
        }
        let mut resource = entry["resource"].clone();
        resource["owner"] = json!(self.scope.account);
        let folder = local_resources::launch_folder(&db, &resource, None)?
            .ok_or("Reconnect the original checkout.")?;
        if state
            .history
            .stamps
            .iter()
            .any(|(p, s)| FileStamp::of(p).as_ref() != Some(s))
        {
            return Err("The transcript changed during handover. Review it again.".into());
        }
        if state.history.mode.is_some()
            && Path::new(field(&self.source, "path")?).canonicalize().ok()
                != folder.path.canonicalize().ok()
        {
            return Err(
                "Confirm the original project folder before transferring permissions.".into(),
            );
        }
        let runtime = Runtime::open_with_mode(
            &self.tool,
            Some(&self.native),
            &folder.path,
            state.history.mode.as_deref(),
        )?;
        if runtime.native_id() != self.native {
            return Err("The provider opened another session.".into());
        }
        let (db, project) = self.checked()?;
        let restored = local_resources::live_session(&db, &project, entry)?;
        let actual = session_presentation::conversation_messages(&restored.redacted_records);
        if actual.len() != state.history.messages.len()
            || actual
                .iter()
                .zip(&state.history.messages)
                .any(|(row, known)| row.role != known["role"] || redact(&row.text) != known["text"])
        {
            return Err("The conversation changed during handover. Review it again.".into());
        }
        state.released = false;
        state.moving = None;
        state.runtime = Some(Arc::new(runtime));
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
