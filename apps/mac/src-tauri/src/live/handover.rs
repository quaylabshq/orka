//! While a provider is starting, the room can keep its lease and serve the
//! frozen prefix. Only a verified connection can stop the reviewed turn.
use super::*;
use crate::{local_resources, native};

use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Moved,
    Advanced,
}

fn advanced(saved: &[Value], actual: &[Value]) -> Result<bool> {
    if actual.len() < saved.len()
        || actual
            .iter()
            .zip(saved)
            .any(|(row, known)| row["role"] != known["role"] || row["text"] != known["text"])
    {
        return Err("Session history changed. Review the session and try again.".into());
    }
    Ok(actual.len() > saved.len())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Intent<'a> {
    Original,
    Continue(Option<&'a str>),
    Fork,
}

#[derive(Clone)]
pub(super) struct Waiting {
    token: Uuid,
    review: String,
    room: Option<String>,
}

impl Waiting {
    pub(super) fn new(review: &str, room: Option<String>) -> Self {
        Self {
            token: Uuid::new_v4(),
            review: review.into(),
            room,
        }
    }
}

struct Transfer {
    token: Option<Uuid>,
    room: Option<String>,
    paths: Vec<PathBuf>,
    mode: Option<live_runtime::InheritedMode>,
}

impl Host {
    pub(super) fn inherited_mode(&self, records: &[Value]) -> Option<live_runtime::InheritedMode> {
        let root = self.source["path"].as_str()?;
        if self.tool == "claude" {
            transcript::recorded_mode(records, &self.native, root)
                .map(live_runtime::InheritedMode::Stream)
        } else {
            live_runtime::recorded_sandbox(records, &self.native, Path::new(root))
        }
    }

    pub(super) fn connect_original(
        &self,
        review: &str,
        intent: Intent<'_>,
        waiting: Option<&Waiting>,
    ) -> Result<()> {
        let entry = self.entry.as_ref().ok_or("Already controlled here.")?;
        let room = self.lock()?.room.clone();
        // If a turn landed during startup its place relative to the provider's
        // fork is ambiguous. Discard the unused child and rebase once before
        // accepting any input. Never replay a prompt.
        for _ in 0..2 {
            self.refresh(false)?;
            let transfer = {
                let mut state = self.lock()?;
                if state.runtime.is_some()
                    || state.mailbox.is_some()
                    || state.waiting.as_ref().map(|pending| pending.token)
                        != waiting.map(|pending| pending.token)
                    || waiting.is_some_and(|pending| pending.room != room)
                    || state.transferring
                    || state.ending
                    || state.room != room
                {
                    return Err("Control is already changing.".into());
                }
                Review::check(review, &self.id, &state, &state.preview()?)?;
                let transfer = Transfer {
                    token: waiting.map(|w| w.token),
                    room: state.room.clone(),
                    paths: state
                        .history
                        .stamps
                        .iter()
                        .map(|(path, _)| path.clone())
                        .collect(),
                    mode: state.history.mode.clone(),
                };
                state.transferring = true;
                transfer
            };
            let result = self.open_transfer(entry, transfer, intent, review);
            self.lock()?.transferring = false;
            self.signal();
            if result? == Outcome::Moved {
                return Ok(());
            }
        }
        Err("New messages arrived during the move. Try moving control again.".into())
    }

    fn defer_transfer(&self, review: &str, transfer: Transfer) -> Result<Outcome> {
        let mut state = self.lock()?;
        if state.room != transfer.room
            || state.ending
            || state.waiting.as_ref().map(|w| w.token) != transfer.token
        {
            return Err("Sharing changed during the move.".into());
        }
        if state.waiting.is_none() {
            state.waiting = Some(Waiting::new(review, transfer.room));
        }
        state.moving = None;
        Ok(Outcome::Moved)
    }

    fn open_transfer(
        &self,
        entry: &Value,
        transfer: Transfer,
        intent: Intent<'_>,
        review: &str,
    ) -> Result<Outcome> {
        let (db, project) = self.checked()?;
        let (current, source) = local_resources::live_entry(&db, &project, &self.resource)?;
        if !transcript::usable(&current, &self.scope.account)
            || source["nativeId"] != self.native
            || source["resource"]["source"] != self.tool
            || transfer.paths.is_empty()
        {
            return Err("Reopen the session in its original project.".into());
        }
        let folder = local_resources::launch_folder(&db, &current, None)?
            .ok_or("Reconnect the original checkout.")?;
        if transfer.mode.is_some()
            && Path::new(field(&self.source, "path")?).canonicalize().ok()
                != folder.path.canonicalize().ok()
        {
            return Err(
                "Confirm the original project folder before transferring permissions.".into(),
            );
        }
        // The original process can outlive this thread. Once the writer
        // unlocks it, a stale process hook must not keep the transfer pending.
        let has_lock = self.tool == "codex"
            && directory::writer_path(&self.native).is_some_and(|p| p.is_file());
        let active = live_runtime::active(&self.tool, &self.native)?
            || (!has_lock
                && native::active_for_resume(&db, &self.native, &self.tool, &transfer.paths));
        let mode = transfer.mode.as_ref();
        let copy = || Runtime::continue_from(&self.tool, &self.native, &folder.path, mode);
        let mut fork = intent == Intent::Fork;
        let mut mailbox = None;
        let runtime = if fork {
            if !active {
                return Err("The original session has closed. Resume it here instead.".into());
            }
            Some(copy()?)
        } else if !active {
            Some(Runtime::open_with_mode(
                &self.tool,
                Some(&self.native),
                &folder.path,
                mode.filter(|_| self.tool == "claude")
                    .map(live_runtime::InheritedMode::label),
            )?)
        } else if transfer.token.is_some() && intent == Intent::Original {
            return Ok(Outcome::Moved);
        } else if self.tool == "claude" {
            let Ok(inbox) = mailbox::Inbox::attach(&self.native, &folder.path) else {
                return self.defer_transfer(review, transfer);
            };
            mailbox = Some(inbox);
            None
        } else if let Ok(joined) = Runtime::join(&self.native, &folder.path, mode) {
            Some(joined)
        } else if matches!(intent, Intent::Continue(_)) {
            // A private writer cannot be interrupted from a second server.
            // The provider snapshots saved history into an idle child even
            // when the parent is mid-turn. Never replay the parent's input.
            fork = true;
            Some(copy()?)
        } else {
            let Ok(inbox) =
                mailbox::Inbox::queue(&self.native, &folder.path, &transfer.paths, mode)
            else {
                return self.defer_transfer(review, transfer);
            };
            mailbox = Some(inbox);
            None
        };
        if runtime
            .as_ref()
            .is_some_and(|r| (r.native_id() == self.native) == fork)
        {
            return Err("The provider opened an unexpected session.".into());
        }
        let (db, project) = self.checked()?;
        let restored = local_resources::live_session(&db, &project, entry)?;
        let actual = mailbox::conversation(&restored.redacted_records, &self.native);
        let context = self.session_context(&db, &self.native)?;
        let mut state = self.lock()?;
        if state.room != transfer.room
            || state.ending
            || state.waiting.as_ref().map(|w| w.token) != transfer.token
        {
            return Err("Sharing changed during the move. Try again.".into());
        }
        if self.inherited_mode(&restored.redacted_records) != transfer.mode
            || context.iter().any(|id| !state.history.context.contains(id))
        {
            return Err("Session access changed. Review the session and try again.".into());
        }
        if let Some(inbox) = &mut mailbox {
            inbox.note_turn(&restored.redacted_records);
        }
        // Inbox sessions keep following the same transcript across a turn
        // boundary. No snapshot handoff or replay is required.
        if advanced(&state.history.messages, &actual)? && mailbox.is_none() {
            return Ok(Outcome::Advanced);
        }
        if fork {
            let runtime = runtime.as_ref().ok_or("Missing fork.")?;
            let mut refs = state.history.context.clone();
            let parent = json!(self.resource);
            if !refs.contains(&parent)
                && !db::rows(
                    &db,
                    "SELECT value FROM resources WHERE id=? AND project=?",
                    &[&self.resource, &self.scope.project],
                )?
                .is_empty()
            {
                refs.push(parent);
            }
            db::set(
                &db,
                &format!(
                    "sessionSources:{}:{}",
                    self.scope.project,
                    runtime.native_id()
                ),
                &json!(refs),
            )?;
            // A parent may still be waiting for its first upload. Keep the
            // local link, but send only the sources that apply at review time.
            crate::session_forks::resolve_local_parents(&db, &self.source, &self.tool, &mut refs)?;
            state.history.context = refs;
        } else if let (Intent::Continue(Some(turn)), Some(joined)) = (intent, &runtime) {
            // The owner may have started another turn during the handoff.
            // Match both the saved transcript and the live connection.
            if transcript::active_turn(&restored.redacted_records) == Some(turn) {
                joined.interrupt_if_current(turn)?;
            }
        }
        if runtime.is_some() {
            freeze_tools(&mut state.history.tools, fork);
        }
        state.released = false;
        state.moving = None;
        state.waiting = None;
        state.history.observed = mailbox.is_some();
        state.mailbox = mailbox;
        state.runtime = runtime.map(Arc::new);
        Ok(Outcome::Moved)
    }
}

// A joined runtime restores its own in-flight tools. A fork keeps the
// incomplete steps as history, but they never run in the new thread.
fn freeze_tools(tools: &mut Vec<Value>, fork: bool) {
    tools.retain_mut(|call| {
        if call["status"] != "running" {
            return true;
        }
        if fork {
            call["status"] = json!("interrupted");
        }
        fork
    });
}

#[test]
fn a_move_never_leaves_a_running_tool_in_the_frozen_prefix() {
    let calls = vec![json!({"status":"completed"}), json!({"status":"running"})];
    let mut fork = calls.clone();
    freeze_tools(&mut fork, true);
    assert_eq!(fork[0], calls[0]);
    assert_eq!(fork[1]["status"], "interrupted");
    let mut joined = calls.clone();
    freeze_tools(&mut joined, false);
    assert_eq!(joined, calls[..1]);
}

#[test]
fn a_reply_saved_during_startup_requires_a_fresh_boundary() {
    let saved = [json!({"role":"user","text":"Run the checks"})];
    let mut rows = saved.to_vec();
    assert_eq!(advanced(&saved, &rows), Ok(false));
    rows.push(json!({"role":"assistant","text":"All passed"}));
    assert_eq!(advanced(&saved, &rows), Ok(true));
    rows[0]["text"] = json!("Rewritten");
    assert!(advanced(&saved, &rows).is_err());
    assert!(advanced(&saved, &[]).is_err());
}

// A legacy move can only resume after the original writer releases control.
pub(super) fn on_change(host: &Arc<Host>) {
    let host = host.clone();
    tauri::async_runtime::spawn(async move {
        let _ = blocking(move || {
            let waiting = {
                let mut state = host.lock()?;
                if state.transferring || state.ending {
                    return Ok(());
                }
                if let Some(id) = state.stopped_id().map(str::to_owned) {
                    if state.room.is_none() {
                        drop(state);
                        if let Err(error) = host.resume_stopped(None, &id) {
                            let mut state = host.lock()?;
                            if state.stopped_id() == Some(&id) {
                                state.warning = Some(error);
                            }
                        }
                    } else {
                        // A shared input must be checked against a fresh room
                        // snapshot by the serialized publisher before starting.
                        state.released = true;
                        drop(state);
                    }
                    host.signal();
                    return Ok(());
                }
                let Some(waiting) = state.waiting.clone() else {
                    return Ok(());
                };
                waiting
            };
            let result = match live_runtime::active(&host.tool, &host.native) {
                Ok(true) => return Ok(()),
                Ok(false) => {
                    host.connect_original(&waiting.review, Intent::Original, Some(&waiting))
                }
                Err(error) => Err(error),
            };
            let mut state = host.lock()?;
            if state
                .waiting
                .as_ref()
                .is_some_and(|w| w.token == waiting.token)
                && !state.transferring
                && result.is_err()
            {
                state.waiting = None;
                state.warning =
                    Some("Couldn’t move the session. Review the original and try again.".into());
            }
            let connected = result.is_ok() && state.runtime.is_some();
            drop(state);
            if connected {
                events::observe(&host)?;
            }
            host.signal();
            events::tell(&host.scope, "catalog");
            Ok(())
        })
        .await;
    });
}
