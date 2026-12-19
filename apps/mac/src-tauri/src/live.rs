//! One local controller per native conversation. A room is a revocable lease
//! on its redacted output and queue, independent of the renderer's lifetime.
mod catalog;
mod directory;
pub(crate) mod events;
mod evidence;
mod handover;
mod inventory;
pub(crate) use inventory::project_synced;
mod local_queue;
mod mailbox;
mod relay;
pub(crate) mod transcript;

use crate::{
    db::{self, Result},
    live_runtime::{self, Runtime},
    selective_sharing, sources,
};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex, MutexGuard},
};
use uuid::Uuid;

type Hosts = HashMap<String, Arc<Host>>;
static HOSTS: LazyLock<Mutex<Hosts>> = LazyLock::new(Mutex::default);
fn hosts() -> Result<MutexGuard<'static, Hosts>> {
    HOSTS
        .lock()
        .map_err(|_| "Reopen the app to reconnect local sessions.".into())
}

fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("Missing {key}."))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| "The local session stopped unexpectedly.")?
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Scope {
    account: String,
    origin: String,
    project: String,
    device: String,
    profile: String,
}

fn check_access(db: &Connection, user: &Value, origin: &Value) -> Result<()> {
    if !crate::agent_sessions::live_enabled(db, user, origin)? {
        return Err("Live is unavailable for this account.".into());
    }
    Ok(())
}

impl Scope {
    fn from(input: &Value) -> Result<Self> {
        let cache = db::CacheScope::current()?;
        let db = cache.open()?;
        selective_sharing::context(&db, input)?;
        check_access(&db, &input["accountId"], &input["serviceOrigin"])?;
        Ok(Self {
            account: field(input, "accountId")?.into(),
            origin: field(input, "serviceOrigin")?.trim_end_matches('/').into(),
            project: field(input, "projectId")?.into(),
            device: db::device(&db)?,
            profile: cache
                .account_scope_digest()
                .ok_or("Sign in before going live.")?,
        })
    }

    fn open(&self) -> Result<(Connection, Value)> {
        let cache = db::CacheScope::current()?;
        if cache.account_scope_digest().as_ref() != Some(&self.profile) {
            return Err("Account changed.".into());
        }
        let db = cache.open()?;
        let project = selective_sharing::context(
            &db,
            &json!({"accountId":self.account,"serviceOrigin":self.origin,"projectId":self.project}),
        )?;
        check_access(&db, &json!(self.account), &json!(self.origin))?;
        if db::device(&db)? != self.device {
            return Err("Device changed.".into());
        }
        Ok((db, project))
    }
}

struct Host {
    id: String,
    scope: Scope,
    source: Value,
    tool: String,
    native: String,
    resource: String,
    entry: Option<Value>,
    state: Mutex<State>,
    heartbeat: tokio::sync::Mutex<()>,
    changed: tokio::sync::Notify,
}

struct State {
    title: String,
    runtime: Option<Arc<Runtime>>,
    mailbox: Option<mailbox::Inbox>,
    resumed: Option<String>,
    waiting: Option<handover::Waiting>,
    outbox: local_queue::Queue,
    share_details: bool,
    pending_share: bool,
    share_catalog: bool,
    inventory: Option<inventory::Snapshot>,
    history: transcript::Transcript,
    watcher: Option<notify::RecommendedWatcher>,
    room: Option<String>,
    warning: Option<String>,
    notices: Vec<Value>,
    closed: bool,
    ending: bool,
    released: bool,
    moving: Option<Uuid>,
    transferring: bool,
    veto: Option<(String, u64, std::time::Instant)>,
}

impl State {
    fn shareable(&self) -> bool {
        self.runtime.as_ref().is_some_and(|r| r.shareable())
            || (self.mailbox.is_some() && self.history.observed)
    }

    fn preview(&self) -> Result<Value> {
        let view = self
            .runtime
            .as_ref()
            .map(|r| r.snapshot())
            .or_else(|| {
                self.mailbox
                    .as_ref()
                    .map(|m| m.snapshot(self.history.observed))
            })
            .unwrap_or_else(|| {
                json!({
                    "control":"watch","state":if self.history.observed {"working"}else{"idle"}
                })
            });
        let mut messages = self.history.messages.clone();
        for message in view["messages"].as_array().into_iter().flatten() {
            let row = transcript::clean_message(message)?;
            messages.push(row);
        }
        let permission = view["permissionMode"]
            .as_str()
            .or(self
                .history
                .mode
                .as_ref()
                .map(live_runtime::InheritedMode::label))
            .unwrap_or("Managed by the original app");
        let mut tools = self.history.tools.clone();
        for mut call in view["tools"].as_array().into_iter().flatten().cloned() {
            call["position"] = json!(
                self.history.messages.len()
                    + call["position"].as_u64().unwrap_or_default() as usize
            );
            tools.push(call);
        }
        tools.drain(..tools.len().saturating_sub(128));
        let timeline = json!({"tools":tools,"model":view["model"].as_str().unwrap_or_default(),"effort":view["effort"].as_str().unwrap_or_default()});
        Ok(
            json!({"integrations":view["integrations"],"modelName":view["modelName"],"timeline":timeline,"messages":messages,"partial":view["partial"],"approval":view["approval"],
            "accountMode":view["accountMode"],"permissionMode":permission,"activity":view["activity"],
            "state":view["state"],"control":view["control"],"turnId":view["turnId"],"error":view["error"],
            "shareable":self.shareable(),"connection":view["connection"],"pendingDelivery":view["pendingDelivery"] == true,
            "deliveryPaused":view["deliveryPaused"] == true,
            "waitingForRelease":self.waiting.is_some(),
            "roomId":self.room,"warning":self.warning,"awaitingMove":self.moving.is_some()}),
        )
    }
}

// New messages and tool activity may arrive during review. Bind the decision
// to the reviewed prefix, checkout permissions and access instead.
#[derive(serde::Serialize, serde::Deserialize)]
struct Review {
    through: usize,
    prefix: String,
}

impl Review {
    fn prefix(host: &str, state: &State, view: &Value, messages: &[Value]) -> Result<String> {
        let timeline = &view["timeline"];
        let bytes = serde_json::to_vec(&(
            host,
            &state.title,
            &state.history.context,
            messages,
            &view["control"],
            &view["shareable"],
            &view["integrations"],
            &view["permissionMode"],
            &view["accountMode"],
            &timeline["model"],
            &timeline["effort"],
        ))
        .map_err(|e| e.to_string())?;
        Ok(db::digest(&bytes))
    }

    fn issue(host: &str, state: &State, view: &Value) -> Result<String> {
        let messages = view["messages"]
            .as_array()
            .ok_or("Conversation unavailable.")?;
        serde_json::to_string(&Self {
            through: messages.len(),
            prefix: Self::prefix(host, state, view, messages)?,
        })
        .map_err(|e| e.to_string())
    }

    fn check(token: &str, host: &str, state: &State, view: &Value) -> Result<()> {
        let reopen = "Session details changed. Review the session and try again.";
        let review: Self = serde_json::from_str(token).map_err(|_| reopen)?;
        let messages = view["messages"]
            .as_array()
            .and_then(|rows| rows.get(..review.through))
            .filter(|rows| !rows.is_empty())
            .ok_or(reopen)?;
        if Self::prefix(host, state, view, messages)? != review.prefix {
            return Err(reopen.into());
        }
        Ok(())
    }
}

fn session_title(value: &Value) -> Result<String> {
    let title = transcript::redact(value.as_str().unwrap_or_default().trim());
    if title.is_empty() || title.chars().count() > 120 || title.chars().any(char::is_control) {
        return Err("Enter a session name up to 120 characters.".into());
    }
    Ok(title)
}

impl Host {
    #[allow(clippy::too_many_arguments)]
    fn new(
        scope: Scope,
        source: Value,
        tool: String,
        native: String,
        title: String,
        resource: String,
        entry: Option<Value>,
        runtime: Option<Runtime>,
    ) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            scope,
            source,
            tool,
            native,
            resource,
            entry,
            heartbeat: tokio::sync::Mutex::new(()),
            changed: tokio::sync::Notify::new(),
            state: Mutex::new(State {
                title,
                runtime: runtime.map(Arc::new),
                watcher: None,
                outbox: Default::default(),
                share_details: false,
                pending_share: false,
                share_catalog: false,
                inventory: None,
                history: transcript::Transcript {
                    tools: vec![],
                    messages: Vec::new(),
                    context: Vec::new(),
                    stamps: Vec::new(),
                    observed: false,
                    active_turn: None,
                    mode: None,
                },
                room: None,
                warning: None,
                notices: Vec::new(),
                closed: false,
                ending: false,
                released: false,
                moving: None,
                mailbox: None,
                resumed: None,
                waiting: None,
                transferring: false,
                veto: None,
            }),
        }
    }
    fn signal(&self) {
        self.changed.notify_one();
        events::tell(&self.scope, "local");
    }
    fn lock(&self) -> Result<MutexGuard<'_, State>> {
        let state = self
            .state
            .lock()
            .map_err(|_| "Local session unavailable.")?;
        if state.closed {
            return Err("Session closed.".into());
        }
        Ok(state)
    }
    fn checked(&self) -> Result<(Connection, Value)> {
        let (db, project) = self.scope.open()?;
        let source = sources::select(&project, self.source["sourceId"].as_str())?;
        for key in ["path", "folderIdentity", "sourceId"] {
            if source[key] != self.source[key] {
                return Err("The connected project folder changed.".into());
            }
        }
        sources::validate(&source)?;
        Ok((db, project))
    }
    fn controlled_id(&self) -> Option<String> {
        self.lock()
            .ok()?
            .runtime
            .as_ref()
            .map(|r| r.native_id().to_owned())
    }
    fn summary(&self) -> Result<Value> {
        let state = self.lock()?;
        let waiting = state.waiting.is_some();
        Ok(json!({
            "localId":self.id, "title":state.title, "source":self.tool, "roomId":state.room,
            "continued":state.runtime.as_ref().is_some_and(|r|r.native_id()!=self.native),
            "waitingForRelease":waiting,
            "running":waiting || state.stopped_id().is_some() ||
                state.runtime.as_ref().map_or(state.history.observed, |runtime| runtime.shareable())
        }))
    }
    fn cancel_connection(&self) -> Result<()> {
        let mut state = self.lock()?;
        state.moving = None;
        state.waiting = None;
        drop(state);
        self.signal();
        Ok(())
    }
    fn view(&self) -> Result<Value> {
        self.local_view(None)
    }
    fn local_view(&self, known: Option<&str>) -> Result<Value> {
        self.refresh(false)?;
        let state = self.lock()?;
        let mut view = state.preview()?;
        view["review"] = json!(Review::issue(&self.id, &state, &view)?);
        // Only the local owner can request an interruption during a move.
        if view["control"] == "watch" {
            view["sourceTurnId"] = json!(state.history.active_turn);
        }
        if let Some(runtime) = &state.runtime {
            runtime.include_previews(&mut view)?;
            view["forkedMidTurn"] =
                json!(runtime.native_id() != self.native && state.history.active_turn.is_some());
            view["timeline"]["modelName"] = view["modelName"].take();
            view["pendingShare"] = json!(state.pending_share);
            if let Some(index) = &state.inventory {
                index.include(&mut view, known);
            }
        }
        view["commands"] = json!(state.outbox.rows(&self.scope.account));
        drop(state);
        view["folder"] = self.source["path"].clone();
        view.as_object_mut()
            .unwrap()
            .extend(self.summary()?.as_object().unwrap().clone());
        Ok(view)
    }
    fn start(scope: Scope, input: &Value) -> Result<Self> {
        let (db, project) = scope.open()?;
        let source = sources::select(&project, input["sourceId"].as_str())?;
        sources::validate(&source)?;
        let tool = transcript::provider(input)?;
        let title = session_title(&input["title"])?;
        let folder = PathBuf::from(field(&source, "path")?);
        let runtime = if input["integrations"] == true {
            Runtime::start(tool, None, &folder, None, true)?
        } else {
            Runtime::open(tool, None, &folder)?
        };
        if let Some(mode) = input.get("mode") {
            runtime.configure(
                &json!({"setting":"permission","value":mode,"confirmed":input["confirmed"]}),
            )?;
        }
        let resource = crate::indexer::agent_session_id(
            &db,
            &source,
            tool,
            runtime.native_id(),
            &format!("{tool}/{}", runtime.native_id()),
        )?;

        let host = Self::new(
            scope,
            source,
            tool.into(),
            runtime.native_id().into(),
            title,
            resource,
            None,
            Some(runtime),
        );
        host.lock()?.pending_share = input["shareLive"] == true;
        Ok(host)
    }

    fn local_action(&self, action: &str, input: &Value) -> Result<Value> {
        if action == "close" {
            let mut state = self.lock()?;
            if state.room.is_some() {
                return Err("End Live before closing this session.".into());
            }
            if let Some(inbox) = state.mailbox.as_mut().filter(|m| m.pending_queue()) {
                inbox.cancel_pending(None)?;
            }
            state.closed = true;
            drop(state);
            hosts()?.remove(&self.id);
            return Ok(json!({"ok":true}));
        }
        if action == "cancel-share" {
            let mut state = self.lock()?;
            if !state.pending_share || state.room.is_some() {
                return Err("Sharing has already changed. Check the Live session.".into());
            }
            state.pending_share = false;
            return Ok(json!({"ok":true}));
        }
        if action == "local" {
            return self.local_view(input["catalogRevision"].as_str());
        }
        self.checked()?;
        if action.starts_with("local-") {
            return self.queued(action, input);
        }
        if matches!(action, "move" | "fork") {
            if self.lock()?.room.as_deref() != input["roomId"].as_str() {
                return Err("Sharing changed. Reopen the session before moving it.".into());
            }
            let intent = if action == "fork" {
                handover::Intent::Fork
            } else if self.tool == "codex" && input["allowContinuation"] == true {
                handover::Intent::Continue(input["interruptTurnId"].as_str())
            } else {
                handover::Intent::Original
            };
            self.connect_original(field(input, "review")?, intent, None)?;
            return self.view();
        }
        if matches!(action, "send" | "cancel-delivery")
            && self
                .lock()?
                .mailbox
                .as_ref()
                .is_some_and(mailbox::Inbox::is_queue)
        {
            self.refresh(false)?;
        }
        let mut state = self.lock()?;
        if action == "cancel-delivery" && state.room.is_none() && !state.ending {
            state
                .mailbox
                .as_mut()
                .ok_or("No pending message.")?
                .cancel_pending(None)?;
            return Ok(json!({"ok":true}));
        }
        if action == "send" && state.mailbox.is_some() {
            if state.ending || state.room.is_some() {
                return Err("Send through the shared queue.".into());
            }
            let id = Uuid::new_v4().to_string();
            state.deliver_to_inbox(&id, field(input, "text")?, input)?;
            return Ok(json!({"ok":true}));
        }
        let runtime = state
            .runtime
            .clone()
            .ok_or("Move this session here first.")?;
        match action {
            "send" => {
                if state.outbox.pending() && !input["turnId"].is_string() {
                    return Err("Send through the local queue.".into());
                }
                if state.ending || (state.room.is_some() && runtime.shareable()) {
                    return Err("Send through the shared queue.".into());
                }
                let text = field(input, "text")?;
                if text.len() > 65536 {
                    return Err("Shorten the message.".into());
                }
                let id = Uuid::new_v4().to_string();
                runtime.send_with_images(
                    text,
                    &id,
                    input["turnId"].as_str(),
                    &live_runtime::images::Images::parse(input)?,
                )?;
            }
            "options" => {
                return runtime.options(input["section"].as_str().unwrap_or("integrations"))
            }
            "setting" => {
                if state.ending || state.moving.is_some() {
                    return Err("The live session is changing. Try again.".into());
                }
                runtime.configure(input)?;
            }
            "interrupt" => runtime.interrupt()?,
            "answer" => runtime.answer(field(input, "id")?, input)?,
            "approve" => runtime.approve(field(input, "id")?, input["allow"] == true)?,
            _ => return Err("Unknown local action.".into()),
        }
        Ok(json!({"ok":true}))
    }
}

fn register(host: Host) -> Result<Value> {
    let host = Arc::new(host);
    let view = host.view()?;
    let mut registry = hosts()?;
    if let Some(existing) = registry.values().find(|h| {
        h.tool == host.tool && h.controlled_id().as_deref().unwrap_or(&h.native) == host.native
    }) {
        if existing.scope != host.scope {
            return Err("This session is already open in another project.".into());
        }
        let existing = existing.clone();
        drop(registry);
        return existing.view();
    }
    events::observe(&host)?;
    registry.insert(host.id.clone(), host);
    Ok(view)
}

pub(crate) fn disconnect() {
    events::reset();
    if let Ok(mut registry) = hosts() {
        let active = std::mem::take(&mut *registry);
        drop(registry);
        for host in active.values() {
            if let Ok(mut state) = host.lock() {
                state.closed = true
            }
        }
    }
}

#[tauri::command]
pub(crate) async fn live_command(action: String, input: Value) -> Result<Value> {
    if matches!(action.as_str(), "alerts" | "attention") {
        check_access(&db::open()?, &input["accountId"], &input["serviceOrigin"])?;
    }
    if action == "attention" {
        return relay::attention(&input);
    }
    if action == "alerts" {
        return relay::alerts(&input);
    }
    if action == "unsubscribe" {
        return events::unlisten(&input);
    }
    let scope = Scope::from(&input)?;
    match action.as_str() {
        "subscribe" => return events::listen(scope, &input),
        "discover" => return directory::discover(scope, input["refresh"] == true).await,
        "start" | "open" => {
            return blocking(move || {
                register(if action == "start" {
                    Host::start(scope, &input)?
                } else {
                    transcript::external(scope, field(&input, "resourceId")?)?
                })
            })
            .await
        }
        "list" | "read" | "queue" | "edit" | "cancel" | "steer" | "reorder" | "note" => {
            return relay::client(&scope, &action, &input).await
        }
        _ => {}
    }
    let host = hosts()?
        .get(field(&input, "localId")?)
        .filter(|h| h.scope == scope)
        .cloned()
        .ok_or("Reopen the local session.")?;
    match action.as_str() {
        "prepare-move" => {
            let token = Uuid::new_v4();
            {
                let mut state = host.lock()?;
                if state.runtime.is_some()
                    || state.mailbox.is_some()
                    || state.waiting.is_some()
                    || state.room.as_deref() != Some(field(&input, "roomId")?)
                {
                    return Err("Reopen the original session.".into());
                }
                state.moving = Some(token);
            }
            let weak = Arc::downgrade(&host);
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(120)).await;
                if let Some(host) = weak.upgrade() {
                    if let Ok(mut state) = host.lock() {
                        if state.moving == Some(token) {
                            state.moving = None;
                            drop(state);
                            host.signal();
                        }
                    }
                }
            });
            Ok(json!({"ok":true}))
        }
        "cancel-move" => {
            host.cancel_connection()?;
            Ok(json!({"ok":true}))
        }
        "send" => {
            let worker = host.clone();
            let result = blocking(move || worker.local_action("send", &input)).await?;
            host.signal();
            // The provider has acknowledged this prompt. Sharing failures must
            // never turn a successful delivery into a retryable prompt.
            relay::after_send(host).await;
            Ok(result)
        }
        "rename" => relay::rename(host, &input).await,
        "share" => relay::share(host, input).await,
        "preview-evidence" => blocking(move || evidence::preview(&host, &input)).await,
        "end" | "configure" | "resolve" | "evidence" | "hide" => {
            relay::manage(host, &action, &input).await
        }
        _ => {
            blocking(move || {
                let value = host.local_action(&action, &input)?;
                if matches!(action.as_str(), "move" | "fork") {
                    if value["waitingForRelease"] == true {
                        handover::on_change(&host);
                    } else {
                        events::observe(&host)?;
                    }
                } else if !matches!(action.as_str(), "local" | "options") {
                    host.signal();
                }
                Ok(value)
            })
            .await
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
