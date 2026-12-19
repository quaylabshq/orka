use super::*;
use crate::{session_redaction::SessionRedactor, sync};
use chrono::DateTime;
use live_runtime::images::Images;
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
    if action == "read" {
        Images::check_snapshot(&response)?;
    }
    Ok(response)
}

pub(super) async fn client(scope: &Scope, action: &str, input: &Value) -> Result<Value> {
    request(scope, action, client_body(action, input)?).await
}

fn client_body(action: &str, input: &Value) -> Result<Value> {
    let keys: &[&str] = match action {
        "list" => &[],
        "read" => &["roomId", "cursor", "catalogRevision"],
        "queue" => &["roomId", "id", "text", "turnId", "images"],
        "note" => &["roomId", "id", "position", "text"],
        "edit" => &["roomId", "id", "revision", "text", "images"],
        "cancel" => &["roomId", "id", "revision"],
        "reorder" => &["roomId", "id", "revision", "direction"],
        "steer" => &["roomId", "id", "revision", "turnId"],
        _ => return Err("Unknown Live action.".into()),
    };
    let mut body = json!({});
    for key in keys {
        if let Some(value) = input.get(*key) {
            body[*key] = value.clone()
        }
    }
    if body.get("images").is_some() {
        Images::parse(&body)?;
    }
    if let Some(text) = body["text"].as_str() {
        SessionRedactor::check_upload(text.as_bytes())?;
    }
    Ok(body)
}

fn for_account(input: &Value) -> Result<Vec<Arc<Host>>> {
    let all = hosts()?.values().cloned().collect::<Vec<_>>();
    if all.is_empty() {
        return Ok(Vec::new());
    }
    let current = db::CacheScope::current()?.account_scope_digest();
    let mut matched = Vec::new();
    for host in all {
        if current.as_ref() == Some(&host.scope.profile)
            && input["accountId"] == host.scope.account
            && input["serviceOrigin"]
                .as_str()
                .map(|s| s.trim_end_matches('/'))
                == Some(&host.scope.origin)
        {
            matched.push(host);
        }
    }
    Ok(matched)
}

pub(super) fn alerts(input: &Value) -> Result<Value> {
    let mut notices = Vec::new();
    for host in for_account(input)? {
        notices.extend(host.lock()?.notices.clone());
    }
    Ok(json!(notices))
}

pub(super) fn attention(input: &Value) -> Result<Value> {
    let mut sharing = 0;
    let mut approval = 0;
    for host in for_account(input)? {
        let state = host.lock()?;
        if state.room.is_some() {
            sharing += 1;
        }
        if state
            .runtime
            .as_ref()
            .is_some_and(|r| r.snapshot()["state"] == "approval")
        {
            approval += 1;
        }
    }
    Ok(json!({"sharing":sharing,"approval":approval}))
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
        if !command.get("dueAt").is_some_and(Value::is_null)
            && command["authorId"] != room["ownerId"]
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

fn verify_claim(command: &Value, claimed: &Value, images: &Images) -> Result<()> {
    if claimed["status"] != "claimed"
        || ["id", "text", "authorId", "turnId"]
            .iter()
            .any(|key| claimed[*key] != command[*key])
        || Images::parse(claimed)? != *images
    {
        return Err("The service did not confirm the queued message.".into());
    }
    Ok(())
}

// A private writer can remain open long after the original claim. Check
// the current room and the sender's effective access before starting work.
pub(super) fn may_resume(snapshot: &Value, room: &str, id: &str) -> bool {
    let current = &snapshot["room"];
    if current["roomId"] != room || current["owner"] != true || current["canPrompt"] != true {
        return false;
    }
    let Some(command) = snapshot["commands"].as_array().and_then(|rows| {
        rows.iter()
            .find(|c| c["id"] == id && c["status"] == "claimed" && c["turnId"].is_null())
    }) else {
        return false;
    };
    let Some(author) = command["authorId"].as_str() else {
        return false;
    };
    current["ownerId"] == author
        || current["members"].as_array().is_some_and(|people| {
            people
                .iter()
                .any(|p| p["userId"] == author && p["canPrompt"] == true)
        })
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

    fn include_catalog(&self, frame: &mut Value, revision: Option<&str>) -> Result<Option<String>> {
        let state = self.active()?;
        Ok(state
            .inventory
            .as_ref()
            .filter(|_| state.share_catalog)
            .and_then(|index| index.publish(frame, revision)))
    }

    async fn post_frame(&self, action: &str, frame: &mut Value) -> Result<Value> {
        match self.post(action, frame.clone()).await {
            Err(e)
                if frame.get("catalog").is_some()
                    && (e.starts_with("400:") || e.starts_with("413:")) =>
            {
                // An unsupported or rejected index must not stall conversation delivery.
                frame.as_object_mut().unwrap().remove("catalog");
                self.post(action, frame.clone()).await
            }
            result => result,
        }
    }

    fn stop(&self) -> Result<()> {
        let mut state = self.active()?;
        state.room = None;
        state.share_catalog = false;
        state.warning = None;
        state.notices.clear();
        state.veto = None;
        state.ending = false;
        state.released = false;
        state.resumed = None;
        state.moving = None;
        state.waiting = None;
        if !state.history.observed
            || state
                .mailbox
                .as_ref()
                .is_some_and(mailbox::Inbox::pending_queue)
        {
            state.mailbox = None;
        } else if let Some(inbox) = &mut state.mailbox {
            inbox.claim = None;
        }
        drop(state);
        self.host.signal();
        events::tell(&self.host.scope, "alerts");
        events::tell(&self.host.scope, "catalog");
        Ok(())
    }

    fn frame(&self, review: Option<&str>, cursor: usize) -> Result<Value> {
        let (db, project) = self.host.checked()?;
        if sources::paused_upload_sources(&project).contains(&self.host.source["sourceId"]) {
            return Err("Uploads for this folder are paused.".into());
        }
        let state = self.active()?;
        let view = state.preview()?;
        if let Some(token) = review {
            Review::check(token, &self.host.id, &state, &view)?;
        }
        if view["state"] == "offline" {
            return Err("410: The local agent disconnected.".into());
        }
        // The writer can exit between our check and this frame. Publishing
        // watch-only here would revoke the pending sender before the move.
        let control = if view["shareable"] == true || state.stopped_id().is_some() {
            field(&view, "control")?
        } else {
            "watch"
        };
        let mut rows = view["messages"]
            .as_array()
            .and_then(|m| m.get(cursor..))
            .ok_or("The shared history changed.")?
            .to_vec();
        let final_inbox = state.released && state.mailbox.is_some();
        if review.is_some() || (control == "watch" && !final_inbox) {
            for row in &mut rows {
                if let Some(fields) = row.as_object_mut() {
                    fields.remove("commandId");
                }
            }
        }
        let mut frame = json!({"messages":rows,"state":view["state"],"control":control,"contextSources":state.history.context});
        let scope = &self.host.scope;
        if crate::agent_sessions::live_images_enabled(&db, &scope.account, &scope.origin)? {
            frame["supportsImages"] =
                json!(state.mailbox.as_ref().is_none_or(mailbox::Inbox::is_queue));
        }
        frame["timeline"] = view["timeline"].clone();
        if let Some(name) = view["modelName"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 128)
        {
            frame["timeline"]["model"] = json!(transcript::redact(name));
        }
        if !state.share_details {
            for call in frame["timeline"]["tools"]
                .as_array_mut()
                .into_iter()
                .flatten()
            {
                call["input"] = json!("");
                call["output"] = json!("");
            }
        }
        for key in ["accountMode", "permissionMode", "activity"] {
            if let Some(value) = view[key].as_str().filter(|s| !s.is_empty()) {
                frame[key] = json!(transcript::redact(value));
            }
        }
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
        let warning = state.warning.take();
        let old = std::mem::take(&mut state.notices);
        // The server enforces the minimum delay. Start our own clock on
        // observation so a slow connection cannot eat the owner's window.
        let pending = snapshot["commands"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|c| {
                c["status"] == "steering"
                    && !c.get("dueAt").is_some_and(Value::is_null)
                    && c["authorId"] != self.host.scope.account
                    && snapshot["room"]["state"] == "working"
                    && c["turnId"] == snapshot["room"]["turnId"]
            });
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
                    let title = state.title.clone();
                    state.notices.push(
                        json!({"projectId":self.host.scope.project,"roomId":self.id,
                        "id":id,"revision":revision,"title":title,"authorName":c["authorName"],
                        "text":c["text"],"imageCount":c["images"].as_array().map_or(0, Vec::len),"expires":expires}),
                    );
                }
            }
        } else {
            state.veto = None;
        }
        let updated = old != state.notices;
        drop(state);
        if updated {
            events::tell(&self.host.scope, "alerts");
        }
        if warning.is_some() {
            events::tell(&self.host.scope, "local");
        }
        Ok(())
    }

    async fn dispatch(&self, snapshot: &Value) -> Result<()> {
        if self.active()?.ending {
            return Ok(());
        }
        // Inbox acceptance can precede native approval. Confirm only the
        // exact delivered text and ID, including a late echo after a timeout.
        if let Some((id, status)) = self.inbox_receipt(snapshot)? {
            if let Some(status) = status {
                if status == "unknown" && self.confirm_pending(&id).await? {
                    return Ok(());
                }
                self.post("receipt", json!({"id":id,"status":status}))
                    .await?;
                self.host.signal();
            }
            return Ok(());
        }
        // Dispatch is serialized. A claim still present on the next snapshot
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
        let images = Images::parse(command)?;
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
        verify_claim(command, claimed, &images)?;
        let room = Room {
            host: self.host.clone(),
            id: self.id.clone(),
        };
        let receipt_id = id.clone();
        let status = blocking(move || {
            room.host.checked()?;
            if room
                .active()?
                .mailbox
                .as_ref()
                .is_some_and(mailbox::Inbox::is_queue)
            {
                room.host.refresh(false)?;
            }
            let mut state = room.active()?;
            if state.mailbox.is_some() {
                if state.ending
                    || started.elapsed() > Duration::from_secs(5)
                    || target.is_some()
                    || (images.size() > 0
                        && !state.mailbox.as_ref().is_some_and(mailbox::Inbox::is_queue))
                    || !state.shareable()
                {
                    return Ok("failed");
                }
                let mut request = json!({});
                images.include(&mut request);
                return Ok(if state.deliver_to_inbox(&id, &text, &request).is_ok() {
                    "pending"
                } else {
                    "unknown"
                });
            }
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
            Ok(
                if runtime
                    .send_with_images(&text, &id, target.as_deref(), &images)
                    .is_ok()
                {
                    "sent"
                } else {
                    "unknown"
                },
            )
        })
        .await?;
        if status == "pending" {
            self.host.signal();
            return Ok(());
        }
        self.post("receipt", json!({"id":receipt_id,"status":status}))
            .await?;
        Ok(())
    }

    fn warn(&self, message: &str) {
        if let Ok(mut state) = self.active() {
            if state.warning.as_deref() != Some(message) {
                state.warning = Some(message.to_owned());
                drop(state);
                events::tell(&self.host.scope, "local");
            }
        }
    }

    async fn finish(&self, error: Option<String>) {
        let recalled = self.recall_pending().await;
        let error = error.or_else(|| recalled.err());
        if self.stop().is_ok() {
            if let Some(error) = error {
                if let Ok(mut state) = self.host.lock() {
                    state.warning = Some(format!("Sharing stopped. {error}"));
                }
                events::tell(&self.host.scope, "local");
            }
            let _ = self.post("end", json!({})).await;
        }
    }

    // A long turn or a native pause can outlast our receipt deadline. Do
    // one check at that deadline, then wait for the transcript event.
    async fn confirm_pending(&self, id: &str) -> Result<bool> {
        let host = self.host.clone();
        let room = self.id.clone();
        let id = id.to_owned();
        blocking(move || {
            let mut state = host.lock()?;
            if state.room.as_ref() != Some(&room) || state.ending {
                return Ok(false);
            }
            let Some(inbox) = state.mailbox.as_mut() else {
                return Ok(false);
            };
            if inbox.still_queued(&id).unwrap_or(false) {
                inbox.claim = Some((id, None));
                return Ok(true);
            }
            Ok(false)
        })
        .await
    }

    async fn recall_pending(&self) -> Result<()> {
        if !self
            .active()?
            .mailbox
            .as_ref()
            .is_some_and(mailbox::Inbox::pending_queue)
        {
            return Ok(());
        }
        let host = self.host.clone();
        let id = self.id.clone();
        blocking(move || {
            let mut state = host.lock()?;
            if state.room.as_ref() == Some(&id) {
                if let Some(inbox) = state.mailbox.as_mut().filter(|m| m.pending_queue()) {
                    inbox.cancel_pending(Some(&id))?;
                }
            }
            Ok(())
        })
        .await
    }

    async fn resume_released(&self, cursor: usize) -> Result<()> {
        let id = {
            let state = self.active()?;
            if !state.released || state.ending {
                return Ok(());
            }
            let Some(id) = state.stopped_id() else {
                return Ok(());
            };
            id.to_string()
        };
        let snapshot = client(
            &self.host.scope,
            "read",
            &json!({"roomId":self.id,"cursor":cursor}),
        )
        .await?;
        if !may_resume(&snapshot, &self.id, &id) {
            return Err("The waiting message or its sender’s access changed.".into());
        }
        let host = self.host.clone();
        let room = self.id.clone();
        blocking(move || host.resume_stopped(Some(&room), &id)).await?;
        Ok(())
    }

    fn inbox_receipt(&self, snapshot: &Value) -> Result<Option<(String, Option<&'static str>)>> {
        let mut state = self.active()?;
        if let Some(id) = &state.resumed {
            if snapshot["commands"].as_array().is_some_and(|commands| {
                commands.iter().any(|c| {
                    c["id"] == *id && matches!(c["status"].as_str(), Some("unknown" | "claimed"))
                })
            }) {
                return Ok(Some((id.clone(), Some("sent"))));
            }
            state.resumed = None;
        }
        let Some((id, deadline)) = state.mailbox.as_ref().and_then(|m| m.claim.clone()) else {
            return Ok(None);
        };
        let commands = snapshot["commands"].as_array().ok_or("Missing queue.")?;
        let status = commands
            .iter()
            .find(|c| c["id"] == id)
            .and_then(|c| c["status"].as_str());
        if !matches!(status, Some("claimed" | "unknown")) {
            if let Some(inbox) = state.mailbox.as_mut() {
                inbox.claim = None
            }
            return Ok(None);
        }
        if status == Some("unknown") {
            if let Some(inbox) = state.mailbox.as_mut() {
                inbox.claim = Some((id.clone(), None))
            }
        }
        let delivered = state
            .history
            .messages
            .iter()
            .any(|row| row["commandId"] == id);
        let next = if delivered {
            Some("sent")
        } else if status == Some("claimed") && deadline.is_some_and(|at| Instant::now() >= at) {
            Some("unknown")
        } else {
            None
        };
        Ok(Some((id, next)))
    }

    fn deadline(&self) -> Option<Instant> {
        let state = self.active().ok()?;
        if let Some((_, time)) = state.mailbox.as_ref().and_then(|m| m.claim.as_ref()) {
            return *time;
        }
        if state.notices.is_empty() {
            return None;
        }
        state
            .veto
            .as_ref()
            .map(|(_, _, seen)| *seen + Duration::from_secs(8))
    }

    async fn run(self, mut cursor: usize, mut sent_revision: Option<String>) {
        let mut remote = events::remote(&self.host.scope);
        let mut pending: Option<Value> = None;
        let mut pending_revision = None;
        let mut last_ack = Instant::now();
        let mut lease = last_ack + Duration::from_secs(4);
        let mut retry = None;
        let mut dirty = true;
        let mut connected = *remote.borrow_and_update();
        loop {
            if !self.active().is_ok_and(|s| !s.ending) {
                return;
            }
            let expires = last_ack + Duration::from_secs(55);
            if Instant::now() >= expires {
                self.finish(Some("Lost the Live connection.".into())).await;
                return;
            }
            if !connected || !dirty || retry.is_some() {
                let deadline = if connected {
                    retry
                        .unwrap_or_else(|| self.deadline().unwrap_or(lease).min(lease))
                        .min(expires)
                } else {
                    expires
                };
                tokio::select! {
                    event=remote.changed()=>{
                        if event.is_err(){
                            self.finish(Some("Live updates unavailable.".into())).await;
                            return;
                        }
                        connected = *remote.borrow_and_update();
                        if !connected {
                            self.warn("Reconnecting to Live…");
                            if let Ok(mut state)=self.active(){
                                state.notices.clear();
                                state.veto=None;
                            }
                            events::tell(&self.host.scope,"alerts");
                        }
                        dirty=true;
                    },
                    _=self.host.changed.notified()=>{dirty=true;},
                    _=tokio::time::sleep_until(deadline.into())=>{
                        if !connected {continue;}
                        if retry.take().is_some() || self.deadline().is_some_and(|at|at<=Instant::now()){
                            dirty=true;
                        }
                    }
                }
                if !connected || retry.is_some() {
                    continue;
                }
            }
            let guard = self.host.heartbeat.lock().await;
            if !self.active().is_ok_and(|s| !s.ending) {
                return;
            }
            let result: Result<()> = async {
                if !dirty {
                    // Write-only lease. No snapshots or commands on an idle timer.
                    self.post("lease", json!({})).await?;
                    lease = Instant::now() + Duration::from_secs(4);
                    return Ok(());
                }
                dirty = false;
                let host = self.host.clone();
                blocking(move || host.refresh(false)).await?;
                if let Err(error) = self.resume_released(cursor).await {
                    self.finish(Some(error)).await;
                    return Ok(());
                }
                let frame = self.frame(None, cursor)?;
                if pending
                    .as_ref()
                    .is_some_and(|prior| prior["contextSources"] != frame["contextSources"])
                {
                    return Err("409: Session context changed. Review before sharing again.".into());
                }
                let retrying = pending.is_some();
                let update = pending.get_or_insert(frame);
                if !retrying {
                    pending_revision = self.include_catalog(update, sent_revision.as_deref())?;
                }
                let count = update["messages"].as_array().map_or(0, Vec::len);
                let snapshot = self.post_frame("publish", update).await?;
                if pending_revision.is_some() {
                    sent_revision = pending_revision.take();
                }
                if snapshot["cursor"].as_u64() != Some((cursor + count) as u64) {
                    return Err("409: The shared transcript changed.".into());
                }
                cursor += count;
                pending = None;
                dirty = retrying;
                lease = Instant::now() + Duration::from_secs(4);
                self.remember(&snapshot)?;
                // An unlock during publish belongs to the next frame. Give
                // the waiting submission its handoff before ending the room.
                if self
                    .active()
                    .is_ok_and(|s| s.released && s.stopped_id().is_some())
                {
                    dirty = true;
                    return Ok(());
                }
                if self.active().is_ok_and(|s| {
                    s.released
                        && s.stopped_id().is_none()
                        && s.moving.is_none()
                        && s.waiting.is_none()
                        && !s.transferring
                        && !s.ending
                        && cursor == s.history.messages.len()
                }) {
                    if let Some((id, Some("sent"))) = self.inbox_receipt(&snapshot)? {
                        self.post("receipt", json!({"id":id,"status":"sent"}))
                            .await?;
                    }
                    self.finish(None).await;
                    return Ok(());
                }
                if *remote.borrow() && !remote.has_changed().unwrap_or(true) {
                    if let Err(error) = self.dispatch(&snapshot).await {
                        self.warn(&error);
                        retry = Some(Instant::now() + Duration::from_secs(2));
                    }
                }
                Ok(())
            }
            .await;
            match result {
                Ok(()) => last_ack = Instant::now(),
                Err(error) => {
                    if ["403:", "404:", "409:", "410:", "422:"]
                        .iter()
                        .any(|code| error.starts_with(code))
                    {
                        self.finish(Some(error)).await;
                        return;
                    }
                    self.warn(&error);
                    retry = Some(Instant::now() + Duration::from_secs(2));
                }
            }
            drop(guard);
        }
    }
}

pub(super) async fn after_send(host: Arc<Host>) {
    if !host.lock().is_ok_and(|s| s.pending_share) {
        return;
    }
    if let Err(reason) = begin(host.clone(), None).await {
        if let Ok(mut state) = host.lock() {
            if state.room.is_none() && state.pending_share {
                state.pending_share = false;
                state.warning = Some(format!("Message sent. Live sharing didn’t start. {reason}"));
            }
        }
        host.signal();
    }
}

pub(super) async fn share(host: Arc<Host>, input: Value) -> Result<Value> {
    begin(host, Some(input)).await
}

async fn begin(host: Arc<Host>, request: Option<Value>) -> Result<Value> {
    let worker = host.clone();
    let supports_catalog = blocking(move || {
        worker.refresh(true)?;
        let (db, _) = worker.checked()?;
        crate::agent_sessions::live_catalog_enabled(
            &db,
            &worker.scope.account,
            &worker.scope.origin,
        )
    })
    .await?;
    let room = Room {
        host,
        id: Uuid::new_v4().to_string(),
    };
    let automatic = request.is_none();
    let input = {
        let mut state = room.host.lock()?;
        if state.transferring || state.waiting.is_some() {
            return Err("Wait for control to move before sharing.".into());
        }
        if state.room.is_some() {
            return Err("This session is already live.".into());
        }
        if state.outbox.pending()
            || state
                .mailbox
                .as_ref()
                .is_some_and(mailbox::Inbox::pending_queue)
        {
            return Err("Finish or remove private drafts before sharing.".into());
        }
        let input = match request {
            Some(input) => input,
            None if !state.pending_share => return Ok(Value::Null),
            None => {
                let view = state.preview()?;
                if view["shareable"] != true || view["messages"][0]["role"] != "user" {
                    return Err(
                        "Share this conversation manually when the session is ready.".into(),
                    );
                }
                let review = Review::issue(&room.host.id, &state, &view)?;
                json!({"review":review,"collaborate":true,"blocked":[],"shareCatalog":true})
            }
        };
        state.pending_share = false;
        state.warning = None;
        state.share_details = input["shareDetails"] == true;
        state.share_catalog = supports_catalog && input["shareCatalog"] == true;
        state.room = Some(room.id.clone());
        input
    };
    let result = async {
        let mut frame = room.frame(Some(field(&input, "review")?), 0)?;
        let cursor = frame["messages"].as_array().map_or(0, Vec::len);
        if cursor == 0 {
            return Err("Send a message before sharing this session.".into());
        }
        frame["title"] = json!(room.active()?.title);
        frame["source"] = json!(room.host.tool);
        frame["sourceId"] = room.host.source["sourceId"].clone();
        // A continuation still publishes the original history. Keep that
        // resource bound to owner and publish checks even on a cold client.
        frame["sourceResourceId"] = json!(room.host.resource);
        frame["collaborate"] = json!(input["collaborate"] == true);
        if input["blocked"].is_array(){frame["blocked"]=input["blocked"].clone();}
        let revision = room.include_catalog(&mut frame,None)?;
        let result=match room.post_frame("create",&mut frame).await{
            Ok(result)=>result,
            Err(e) if e.starts_with('4')=>return Err(e),
            Err(_)=> {
                room.host.checked()?;
                room.post("create",frame).await.map_err(|_|"The service may have saved the reviewed conversation. Check shared Sessions before retrying. No further turns will be sent.".to_owned())?
            }
        };
        Ok((result, cursor, revision))
    }
    .await;
    match result {
        Ok((result, cursor, revision)) => {
            room.host.signal();
            events::tell(&room.host.scope, "catalog");
            tauri::async_runtime::spawn(room.run(cursor, revision));
            Ok(result)
        }
        Err(error) => {
            let _ = room.stop();
            if automatic {
                if let Ok(mut state) = room.host.lock() {
                    if state.room.is_none() {
                        state.warning =
                            Some(format!("Message sent. Live sharing didn’t start. {error}"));
                    }
                }
            }
            Err(error)
        }
    }
}

pub(super) async fn rename(host: Arc<Host>, input: &Value) -> Result<Value> {
    let title = session_title(&input["title"])?;
    let _guard = host.heartbeat.lock().await;
    let room_id = input["roomId"].as_str();
    {
        let (db, _) = host.checked()?;
        let mut state = host.lock()?;
        if state.room.as_deref() != room_id || state.ending {
            return Err("Reopen the current session before renaming it.".into());
        }
        if room_id.is_none() {
            state.title.clone_from(&title);
        } else if !crate::agent_sessions::live_rename_enabled(
            &db,
            &host.scope.account,
            &host.scope.origin,
        )? {
            return Err("Update the service to rename a shared session.".into());
        }
    }
    if let Some(id) = room_id {
        let room = Room {
            host: host.clone(),
            id: id.into(),
        };
        room.post("rename", json!({"title":title})).await?;
        room.active()?.title = title;
    }
    events::tell(&host.scope, "catalog");
    host.signal();
    Ok(json!({"ok":true}))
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
            let recalled = room.recall_pending().await;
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
            recalled.map_err(|_| "Live ended. Check the original queue for a pending message.")?;
            flush.map_err(|_| {
                "Live ended. The latest messages may be missing from the saved conversation."
            })?;
            Ok(result)
        }
        "hide" => {
            room.post(
                "hide",
                json!({"userId":input["userId"],"hidden":input["hidden"]}),
            )
            .await
        }
        "evidence" => {
            let host = room.host.clone();
            let data = input.clone();
            let mut preview = blocking(move || evidence::preview(&host, &data)).await?;
            if preview["review"] != field(input, "review")? {
                return Err("The source changed. Review it again.".into());
            }
            preview.as_object_mut().unwrap().remove("review");
            preview["id"] = json!(field(input, "id")?);
            room.post("evidence", preview).await
        }
        "configure" => {
            if input["collaborate"] == true && !room.active()?.shareable() {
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
            let _guard = room.host.heartbeat.lock().await;
            let host = room.host.clone();
            let target = room.id.clone();
            let id = field(input, "id")?.to_owned();
            let failed = input["status"] == "failed";
            blocking(move || {
                let mut state = host.lock()?;
                if state.room.as_ref() != Some(&target) || state.ending {
                    return Err("Sharing changed. Reopen the session.".into());
                }
                if let Some(inbox) = &mut state.mailbox {
                    inbox.resolve_queue(&id, &target, failed)?;
                }
                Ok(())
            })
            .await?;
            room.post(
                "receipt",
                json!({"id":input["id"],"status":input["status"]}),
            )
            .await
        }
        _ => Err("Unknown host action.".into()),
    }
}

#[test]
fn only_prompt_actions_forward_inline_media() {
    let input = json!({"text":"review", "images":[live_runtime::images::PIXEL]});
    let queued = client_body("queue", &input).unwrap();
    assert_eq!(queued["images"], input["images"]);
    assert!(client_body("note", &input).unwrap().get("images").is_none());
    assert!(client_body("steer", &input)
        .unwrap()
        .get("images")
        .is_none());
    assert!(client_body("edit", &json!({"text":"revised"}))
        .unwrap()
        .get("images")
        .is_none());
    assert_eq!(
        client_body("edit", &json!({"text":"clear","images":[]})).unwrap()["images"],
        json!([])
    );
    assert!(client_body("queue", &json!({"images":["file:///private/image"]})).is_err());
}

#[test]
fn delivery_requires_same_images_on_the_same_turn() {
    let command = json!({"id":"one", "authorId":"me", "text":"hello", "turnId":"current",
        "images":[live_runtime::images::PIXEL],"status":"steering"});
    let images = Images::parse(&command).unwrap();
    let mut claimed = command.clone();
    claimed["status"] = json!("claimed");
    verify_claim(&command, &claimed, &images).unwrap();
    claimed["turnId"] = json!("other");
    assert!(verify_claim(&command, &claimed, &images).is_err());
    claimed["turnId"] = command["turnId"].clone();
    claimed["images"] = json!([]);
    assert!(verify_claim(&command, &claimed, &images).is_err());
}
