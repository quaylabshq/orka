use super::*;
use crate::{session_redaction::SessionRedactor, sync};
use chrono::DateTime;
use std::time::{Duration, Instant};

async fn request(scope: &Scope, action: &str, mut body: Value) -> Result<Value> {
    scope.open()?;
    body["projectId"] = json!(scope.project);
    let response = tokio::time::timeout(
        Duration::from_secs(10),
        sync::api_at(
            &scope.account,
            &scope.origin,
            "POST",
            &format!("/v2/live/{action}"),
            Some(&body),
        ),
    )
    .await
    .map_err(|_| "Live connection timed out. Check the latest state before retrying.")??;
    scope.open()?;
    Ok(response)
}

pub(super) async fn client(scope: &Scope, action: &str, input: &Value) -> Result<Value> {
    let keys: &[&str] = match action {
        "list" => &[],
        "read" => &["roomId", "cursor"],
        "queue" => &["roomId", "id", "text"],
        "edit" => &["roomId", "id", "revision", "text"],
        "cancel" => &["roomId", "id", "revision"],
        "steer" => &["roomId", "id", "revision", "turnId"],
        _ => return Err("Unknown Live action.".into()),
    };
    let mut body = json!({});
    for key in keys {
        if let Some(value) = input.get(*key) {
            body[*key] = value.clone()
        }
    }
    if let Some(text) = body["text"].as_str() {
        SessionRedactor::check_upload(text.as_bytes())?;
    }
    request(scope, action, body).await
}

pub(super) fn alerts(input: &Value) -> Result<Value> {
    let all = hosts()?.values().cloned().collect::<Vec<_>>();
    if all.is_empty() {
        return Ok(json!([]));
    }
    let current = db::CacheScope::current()?.account_scope_digest();
    let mut notices = Vec::new();
    for host in all {
        if current.as_ref() == Some(&host.scope.profile)
            && input["accountId"] == host.scope.account
            && input["serviceOrigin"]
                .as_str()
                .map(|s| s.trim_end_matches('/'))
                == Some(&host.scope.origin)
        {
            notices.extend(host.lock()?.notices.clone());
        }
    }
    Ok(json!(notices))
}

fn time(value: &Value) -> Option<i64> {
    DateTime::parse_from_rfc3339(value.as_str()?)
        .ok()
        .map(|t| t.timestamp_millis())
}

pub(super) fn ready(snapshot: &Value) -> Option<&Value> {
    let commands = snapshot["commands"].as_array()?;
    let room = &snapshot["room"];
    if commands
        .iter()
        .any(|c| matches!(c["status"].as_str(), Some("unknown" | "claimed")))
    {
        return None;
    }
    if room["state"] == "working" && room["turnId"].is_string() {
        let command = commands
            .iter()
            .find(|c| c["status"] == "steering" && c["turnId"] == room["turnId"])?;
        if command["authorId"] != room["ownerId"]
            && time(&command["dueAt"])? > time(&snapshot["serverTime"])?
        {
            return None;
        }
        return Some(command);
    }
    if room["state"] != "idle" {
        return None;
    }
    commands.iter().find(|c| c["status"] == "queued")
}

struct Room {
    host: Arc<Host>,
    id: String,
}
impl Room {
    fn active(&self) -> Result<MutexGuard<'_, State>> {
        let state = self.host.lock()?;
        if state.room.as_ref() != Some(&self.id) {
            return Err("Live session ended.".into());
        }
        Ok(state)
    }

    async fn post(&self, action: &str, mut body: Value) -> Result<Value> {
        if action != "end" {
            self.active().map(drop)?;
        }
        body["deviceId"] = json!(self.host.scope.device);
        body["roomId"] = json!(self.id);
        request(&self.host.scope, action, body).await
    }

    fn stop(&self) -> Result<()> {
        let mut state = self.active()?;
        state.room = None;
        state.warning = None;
        state.notices.clear();
        state.veto = None;
        state.ending = false;
        state.released = false;
        Ok(())
    }

    fn frame(&self, review: Option<&str>, cursor: usize) -> Result<Value> {
        let (_, project) = self.host.checked()?;
        if sources::paused_upload_sources(&project).contains(&self.host.source["sourceId"]) {
            return Err("Uploads for this folder are paused.".into());
        }
        let state = self.active()?;
        let view = state.preview(&self.host.title)?;
        if review.is_some_and(|r| view["review"] != r) {
            return Err("The conversation changed. Review it again before sharing.".into());
        }
        if view["state"] == "offline" {
            return Err("410: The local agent disconnected.".into());
        }
        let control = if view["shareable"] == true {
            field(&view, "control")?
        } else {
            "watch"
        };
        let mut rows = view["messages"]
            .as_array()
            .and_then(|m| m.get(cursor..))
            .ok_or("The shared history changed.")?
            .to_vec();
        if review.is_some() || control == "watch" {
            for row in &mut rows {
                if let Some(fields) = row.as_object_mut() {
                    fields.remove("commandId");
                }
            }
        }
        let mut frame = json!({"messages":rows,"state":view["state"],"control":control,"contextSources":state.history.context});
        if control != "watch" && view["turnId"].is_string() {
            frame["turnId"] = view["turnId"].clone()
        }
        if review.is_none() {
            frame["cursor"] = json!(cursor);
            frame["partial"] = json!(transcript::partial(
                view["partial"].as_str().unwrap_or_default()
            ));
        }
        SessionRedactor::check_upload(frame.to_string().as_bytes())?;
        Ok(frame)
    }

    fn remember(&self, snapshot: &Value) -> Result<()> {
        let mut state = self.active()?;
        state.warning = None;
        state.notices.clear();
        // The server enforces the minimum delay. Start our own clock on
        // observation so a slow heartbeat cannot eat the owner's window.
        let pending = snapshot["commands"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|c| c["status"] == "steering" && c["authorId"] != self.host.scope.account);
        if let Some(c) = pending {
            let id = field(c, "id")?;
            let revision = c["revision"].as_u64().ok_or("Missing revision.")?;
            if !state
                .veto
                .as_ref()
                .is_some_and(|(key, rev, _)| key == id && *rev == revision)
            {
                state.veto = Some((id.to_owned(), revision, Instant::now()));
            }
            if let Some((_, _, start)) = &state.veto {
                let remaining = Duration::from_secs(8).saturating_sub(start.elapsed());
                if !remaining.is_zero() {
                    let expires =
                        chrono::Utc::now().timestamp_millis() + remaining.as_millis() as i64;
                    state.notices.push(json!({"projectId":self.host.scope.project,"roomId":self.id,
                        "id":id,"revision":revision,"title":self.host.title,"authorName":c["authorName"],
                        "text":c["text"],"expires":expires}));
                }
            }
        } else {
            state.veto = None;
        }
        Ok(())
    }

    async fn dispatch(&self, snapshot: &Value) -> Result<()> {
        if self.active()?.ending {
            return Ok(());
        }
        // Dispatch is serialized. A claim still present on the next poll
        // lost its acknowledgment. Never send it twice, even after reconnect.
        if let Some(command) = snapshot["commands"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|c| c["status"] == "claimed")
        {
            self.post("receipt", json!({"id":command["id"],"status":"unknown"}))
                .await?;
            return Ok(());
        }
        if !self.active()?.notices.is_empty() {
            return Ok(());
        }
        let Some(command) = ready(snapshot) else {
            return Ok(());
        };
        let mut claim = json!({"id":command["id"],"revision":command["revision"]});
        if command["status"] == "steering" {
            claim["turnId"] = command["turnId"].clone()
        }
        let started = Instant::now();
        let result = self.post("claim", claim).await?;
        let claimed = &result["command"];
        let id = field(command, "id")?.to_owned();
        let text = field(command, "text")?.to_owned();
        let target = command["turnId"].as_str().map(str::to_owned);
        if claimed["id"] != id
            || claimed["text"] != text
            || claimed["authorId"] != command["authorId"]
            || claimed["status"] != "claimed"
        {
            return Err("The service did not confirm the queued message.".into());
        }
        let room = Room {
            host: self.host.clone(),
            id: self.id.clone(),
        };
        let receipt_id = id.clone();
        let status = blocking(move || {
            room.host.checked()?;
            let state = room.active()?;
            let runtime = state.runtime.as_ref().ok_or("Local control unavailable.")?;
            if state.ending || started.elapsed() > Duration::from_secs(5) || !runtime.shareable() {
                return Ok("failed");
            }
            let view = runtime.snapshot();
            if view["turnId"].as_str() != target.as_deref()
                || view["state"] != if target.is_some() { "working" } else { "idle" }
            {
                return Ok("failed");
            }
            // Never re-submit after a timeout. Only the owner can reconcile an unknown outcome.
            Ok(if runtime.send(&text, &id, target.as_deref()).is_ok() {
                "sent"
            } else {
                "unknown"
            })
        })
        .await?;
        self.post("receipt", json!({"id":receipt_id,"status":status}))
            .await?;
        Ok(())
    }

    async fn run(self, mut cursor: usize) {
        let mut pending = None;
        let mut last_ack = Instant::now();
        loop {
            let guard = self.host.heartbeat.lock().await;
            if !self.active().is_ok_and(|s| !s.ending) {
                return;
            }
            let host = self.host.clone();
            let refreshed = blocking(move || host.refresh(false)).await;
            let result: Result<Value> = async {
                refreshed?;
                let frame = self.frame(None, cursor)?;
                if pending
                    .as_ref()
                    .is_some_and(|prior: &Value| prior["contextSources"] != frame["contextSources"])
                {
                    return Err("409: Session context changed. Review before sharing again.".into());
                }
                let pending = pending.get_or_insert(frame);
                let count = pending["messages"].as_array().map_or(0, Vec::len);
                let snapshot = self.post("publish", pending.clone()).await?;
                if snapshot["cursor"].as_u64() != Some((cursor + count) as u64) {
                    return Err("The shared transcript changed.".into());
                }
                cursor += count;
                self.remember(&snapshot)?;
                Ok(snapshot)
            }
            .await;
            let mut delay = Duration::from_millis(750);
            match result {
                Ok(snapshot) => {
                    last_ack = Instant::now();
                    pending = None;
                    // The verified external writer exited. Its last observed
                    // transcript has been acknowledged, so seal this generation.
                    if self.active().is_ok_and(|s| {
                        s.released && !s.ending && cursor == s.history.messages.len()
                    }) {
                        if self.stop().is_ok() {
                            let _ = self.post("end", json!({})).await;
                        }
                        return;
                    }
                    if let Err(error) = self.dispatch(&snapshot).await {
                        if let Ok(mut state) = self.active() {
                            state.warning = Some(error)
                        }
                    }
                }
                Err(error) => {
                    if last_ack.elapsed() >= Duration::from_secs(55)
                        || ["403:", "404:", "409:", "410:", "422:"]
                            .iter()
                            .any(|code| error.starts_with(code))
                    {
                        if self.stop().is_ok() {
                            if let Ok(mut state) = self.host.lock() {
                                state.warning = Some(format!("Sharing stopped. {error}"))
                            }
                            let _ = self.post("end", json!({})).await;
                        }
                        return;
                    }
                    if let Ok(mut state) = self.active() {
                        state.warning = Some(error)
                    }
                    delay = Duration::from_secs(2);
                }
            }
            drop(guard);
            tokio::time::sleep(delay).await;
        }
    }
}

pub(super) async fn share(host: Arc<Host>, input: Value) -> Result<Value> {
    let worker = host.clone();
    blocking(move || worker.refresh(true)).await?;
    let room = Room {
        host,
        id: Uuid::new_v4().to_string(),
    };
    {
        let mut state = room.host.lock()?;
        if state.room.is_some() {
            return Err("This session is already live.".into());
        }
        state.room = Some(room.id.clone());
    }
    let result = async {
        let mut frame = room.frame(Some(field(&input, "review")?), 0)?;
        let cursor = frame["messages"].as_array().map_or(0, Vec::len);
        if cursor == 0 {
            return Err("Send a message before sharing this session.".into());
        }
        frame["title"] = json!(room.host.title);
        frame["source"] = json!(room.host.tool);
        frame["sourceId"] = room.host.source["sourceId"].clone();
        frame["sourceResourceId"] = json!(room.host.resource);
        frame["collaborate"] = json!(input["collaborate"] == true);
        if input["blocked"].is_array(){frame["blocked"]=input["blocked"].clone();}
        let result=match room.post("create",frame.clone()).await{
            Ok(result)=>result,
            Err(e) if e.starts_with('4')=>return Err(e),
            Err(_)=> {
                room.host.checked()?;
                room.post("create",frame).await.map_err(|_|"The service may have saved the reviewed conversation. Check shared Sessions before retrying. No further turns will be sent.".to_owned())?
            }
        };
        Ok((result, cursor))
    }
    .await;
    match result {
        Ok((result, cursor)) => {
            tauri::async_runtime::spawn(room.run(cursor));
            Ok(result)
        }
        Err(error) => {
            let _ = room.stop();
            Err(error)
        }
    }
}

pub(super) async fn manage(host: Arc<Host>, action: &str, input: &Value) -> Result<Value> {
    let room = Room {
        host,
        id: field(input, "roomId")?.into(),
    };
    match action {
        "end" => {
            room.active()?.ending = true;
            // Freeze before waiting for any in-flight publish. Never include
            // private activity that starts after the owner ends Live.
            let frozen = room.host.refresh(false).and_then(|_| room.frame(None, 0));
            let _guard = room.host.heartbeat.lock().await;
            let flush: Result<()> = async {
                let mut frame = frozen?;
                let saved = client(&room.host.scope, "read", &json!({"roomId":room.id})).await?;
                let cursor = saved["cursor"].as_u64().ok_or("Missing server cursor.")? as usize;
                let rows = frame["messages"]
                    .as_array_mut()
                    .ok_or("Conversation unavailable.")?;
                if cursor > rows.len() {
                    return Err("The shared history changed.".into());
                }
                rows.drain(..cursor);
                if !rows.is_empty() {
                    frame["cursor"] = json!(cursor);
                    frame["partial"] = json!("");
                    room.post("publish", frame).await?;
                }
                Ok(())
            }
            .await;
            room.stop()?;
            let result=room.post("end",json!({})).await.map_err(|_|"Sharing stopped on this Mac. Final updates are unconfirmed. The service will mark it offline when the connection expires.")?;
            flush.map_err(|_| {
                "Live ended. The latest messages may be missing from the saved conversation."
            })?;
            Ok(result)
        }
        "configure" => {
            if input["collaborate"] == true
                && !room
                    .active()?
                    .runtime
                    .as_ref()
                    .is_some_and(|r| r.shareable())
            {
                return Err("This local connection supports watching only.".into());
            }
            room.post(
                "configure",
                json!({"collaborate":input["collaborate"],"blocked":input["blocked"]}),
            )
            .await
        }
        "resolve" => {
            if !matches!(input["status"].as_str(), Some("sent" | "failed")) {
                return Err("Choose a delivery outcome.".into());
            }
            room.post(
                "receipt",
                json!({"id":input["id"],"status":input["status"]}),
            )
            .await
        }
        _ => Err("Unknown host action.".into()),
    }
}
