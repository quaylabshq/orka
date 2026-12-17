//! One private, local stdio child per controlled session. A new child never
//! attaches to another process. External sessions require an explicit handover.

mod app_server;
mod approvals;
mod pipe;
mod stream;

use crate::{db::Result, session_redaction::SessionRedactor};
use approvals::Approval;
use pipe::Pipe;
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};
use uuid::Uuid;

const OFFLINE: &str = "The local agent disconnected. Check the original session before continuing.";
const MISMATCH: &str = "The local agent did not confirm this session and its restrictions.";
const UNKNOWN: &str = "Could not confirm delivery. Check the original session before resending.";
const STALE: &str = "The active turn changed. Refresh the session.";
const FAILED: &str =
    "The agent could not finish this turn. Check its local account and usage limits.";
const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Protocol {
    Server,
    Stream,
}

fn protocol(tool: &str) -> Result<Protocol> {
    match tool {
        "codex" => Ok(Protocol::Server),
        "claude" => Ok(Protocol::Stream),
        _ => Err("This agent does not support live control.".into()),
    }
}

fn valid_id(id: &str) -> Result<()> {
    if Uuid::parse_str(id).is_ok_and(|uuid| uuid.to_string() == id && !uuid.is_nil()) {
        Ok(())
    } else {
        Err("Invalid live session or message identifier.".into())
    }
}

/// A busy writer also owns the session while waiting for the next prompt.
pub(crate) fn active(tool: &str, native_id: &str) -> Result<bool> {
    valid_id(native_id)?;
    match protocol(tool)? {
        Protocol::Server => app_server::active(native_id),
        Protocol::Stream => stream::active(native_id),
    }
}

/// Read the running process list once per discovery pass, not per saved chat.
pub(crate) fn registered_sessions() -> Result<std::collections::HashSet<String>> {
    Ok(stream::registry()?
        .iter()
        .filter_map(|r| r["sessionId"].as_str().map(str::to_owned))
        .collect())
}

pub(crate) struct Runtime {
    native_id: String,
    connection: Mutex<Connection>,
}

struct Connection {
    pipe: Pipe,
    session: Session,
}

struct Session {
    protocol: Protocol,
    id: String,
    root: PathBuf,
    shareable: bool,
    offline: bool,
    turn: Option<String>,
    messages: Vec<Value>,
    partial: String,
    approval: Option<Approval>,
    error: Option<&'static str>,
    pending: Option<(String, String)>,
    files: Vec<String>,
}

impl Session {
    fn new(protocol: Protocol, root: PathBuf, id: Option<&str>) -> Self {
        Self {
            protocol,
            root,
            id: id.unwrap_or_default().into(),
            shareable: false,
            offline: false,
            turn: None,
            messages: Vec::new(),
            partial: String::new(),
            approval: None,
            error: None,
            pending: None,
            files: Vec::new(),
        }
    }

    fn record_input(&mut self, id: &str, text: &str) -> Result<()> {
        let Some((expected_id, expected_text)) = self.pending.as_ref() else {
            return Err(MISMATCH.into());
        };
        if id != expected_id || text != expected_text {
            return Err(MISMATCH.into());
        }
        self.messages.push(json!({
            "role":"user", "text":SessionRedactor::text(text), "commandId":id
        }));
        self.pending = None;
        self.partial.clear();
        self.error = None;
        Ok(())
    }

    fn assistant(&mut self, text: &str) {
        self.partial.clear();
        if !text.trim().is_empty() {
            self.messages.push(json!({
                "role":"assistant", "text":SessionRedactor::text(text),
                "files":std::mem::take(&mut self.files)
            }));
        }
    }

    fn complete(&mut self, failed: bool) {
        self.turn = None;
        self.partial.clear();
        self.files.clear();
        self.approval = None;
        self.error = failed.then_some(FAILED);
    }

    fn snapshot(&self) -> Value {
        let state = if self.offline {
            "offline"
        } else if self.approval.is_some() {
            "approval"
        } else if self.turn.is_some() || self.pending.is_some() {
            "working"
        } else {
            "idle"
        };
        let mut snapshot = json!({
            "state":state, "turnId":self.turn, "messages":self.messages,
            "control":if self.protocol == Protocol::Server { "steer" } else { "redirect" },
            // The sharing boundary holds unfinished lines and checks them again.
            "partial":SessionRedactor::text(&self.partial),
        });
        if let Some(request) = &self.approval {
            snapshot["approval"] = request.preview();
        }
        if let Some(error) = self.error {
            snapshot["error"] = json!(error);
        }
        snapshot
    }
}

impl Runtime {
    pub(crate) fn open(tool: &str, native_id: Option<&str>, cwd: &Path) -> Result<Self> {
        let protocol = protocol(tool)?;
        let root = cwd.canonicalize().map_err(|_| MISMATCH)?;
        if !root.is_dir() || root.parent().is_none() {
            return Err(MISMATCH.into());
        }
        if let Some(id) = native_id {
            if active(tool, id)? {
                return Err("Close the original agent before moving control here.".into());
            }
        }
        let session = Session::new(protocol, root, native_id);
        let connection = match protocol {
            Protocol::Server => app_server::open(session)?,
            Protocol::Stream => stream::open(session)?,
        };
        valid_id(&connection.session.id)?;
        Ok(Self {
            native_id: connection.session.id.clone(),
            connection: Mutex::new(connection),
        })
    }

    pub(crate) fn native_id(&self) -> &str {
        &self.native_id
    }

    pub(crate) fn shareable(&self) -> bool {
        self.connection
            .lock()
            .is_ok_and(|mut c| c.drain().is_ok() && c.session.shareable)
    }

    pub(crate) fn snapshot(&self) -> Value {
        let mut c = self.connection.lock().unwrap_or_else(|e| e.into_inner());
        let _ = c.drain();
        c.session.snapshot()
    }

    pub(crate) fn send(
        &self,
        text: &str,
        command_id: &str,
        expected_turn: Option<&str>,
    ) -> Result<()> {
        valid_id(command_id)?;
        if text.trim().is_empty() || text.len() > 64 * 1024 || text.contains('\0') {
            return Err("Enter a shorter, non-empty message.".into());
        }
        let mut c = self.connection.lock().map_err(|_| OFFLINE)?;
        c.verify_control()?;
        if c.session.pending.is_some()
            || c.session.approval.is_some()
            || c.session.turn.as_deref() != expected_turn
            || c.session
                .messages
                .iter()
                .any(|m| m["commandId"] == command_id)
        {
            return Err(STALE.into());
        }
        c.session.pending = Some((command_id.to_owned(), text.to_owned()));
        let dispatched = match c.session.protocol {
            Protocol::Server => app_server::send(&mut c, text, command_id, expected_turn),
            Protocol::Stream => stream::send(&mut c, text, command_id, expected_turn.is_some()),
        };
        // A write or steer acknowledgement alone does not prove delivery.
        if dispatched.is_err()
            || (c.session.pending.is_some() && c.until(|s, _| s.pending.is_none()).is_err())
        {
            c.disconnect();
            return Err(UNKNOWN.into());
        }
        Ok(())
    }

    pub(crate) fn interrupt(&self) -> Result<()> {
        let mut c = self.connection.lock().map_err(|_| OFFLINE)?;
        c.drain()?;
        let turn = c.session.turn.clone().ok_or(STALE)?;
        match c.session.protocol {
            Protocol::Server => {
                let id = &self.native_id;
                app_server::rpc(
                    &mut c,
                    "turn/interrupt",
                    json!({"threadId":id,"turnId":turn}),
                )?;
            }
            Protocol::Stream => {
                stream::control(&mut c, "interrupt")?;
            }
        }
        Ok(())
    }

    pub(crate) fn approve(&self, id: &str, allow: bool) -> Result<()> {
        let mut c = self.connection.lock().map_err(|_| OFFLINE)?;
        c.verify_control()?;
        let req = c
            .session
            .approval
            .take_if(|request| request.id() == id)
            .ok_or(STALE)?;
        let response = req.answer(&mut c.session, allow);
        c.write(response)
    }
}

impl Connection {
    fn verify_control(&mut self) -> Result<()> {
        self.drain()?;
        let result = match self.session.protocol {
            Protocol::Server => app_server::verify(self),
            Protocol::Stream => stream::only_writer(self),
        };
        if let Err(error) = result {
            self.disconnect();
            return Err(error);
        }
        // The provider may have closed a turn or withdrawn a request while
        // we checked the account and writer. Re-evaluate before dispatch.
        self.drain()
    }

    fn disconnect(&mut self) {
        self.session.complete(false);
        self.session.pending = None;
        self.session.offline = true;
        self.session.error = Some(OFFLINE);
        self.pipe.stop();
    }

    fn write(&mut self, message: Value) -> Result<()> {
        if self.pipe.write(message).is_err() {
            self.disconnect();
            return Err(OFFLINE.into());
        }
        Ok(())
    }

    fn process(&mut self, event: &Value) -> Result<()> {
        let result = match self.session.protocol {
            Protocol::Server => app_server::event(&mut self.session, event),
            Protocol::Stream => stream::event(&mut self.session, event),
        };
        match result {
            Ok(Some(response)) => self.write(response)?,
            Ok(None) if self.session.partial.len() <= 1024 * 1024 => (),
            _ => {
                self.disconnect();
                return Err(MISMATCH.into());
            }
        }
        Ok(())
    }

    fn drain(&mut self) -> Result<()> {
        if self.session.offline {
            return Err(OFFLINE.into());
        }
        loop {
            match self.pipe.poll() {
                Ok(Some(event)) => self.process(&event)?,
                Ok(None) => return Ok(()),
                Err(_) => {
                    self.disconnect();
                    return Err(OFFLINE.into());
                }
            }
        }
    }

    fn until(&mut self, done: impl Fn(&Session, &Value) -> bool) -> Result<Value> {
        let end = Instant::now() + TIMEOUT;
        loop {
            let event = self.pipe.receive(end)?;
            self.process(&event)?;
            if done(&self.session, &event) {
                return Ok(event);
            }
        }
    }
}

#[cfg(test)]
mod tests;
