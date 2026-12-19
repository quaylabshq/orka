//! While a provider is starting, the room can keep its lease and serve the
//! frozen prefix. The original writer stays untouched on success or failure.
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

    pub(super) fn takeover(&self, review: &str, fork: bool) -> Result<()> {
        self.connect_original(review, fork, None)
    }

    pub(super) fn connect_original(
        &self,
        review: &str,
        fork: bool,
        waiting: Option<&Waiting>,
    ) -> Result<()> {
        let entry = self.entry.as_ref().ok_or("Already controlled here.")?;
        let room = self.lock()?.room.clone();
        // If a turn landed during startup its place relative to the provider's
        // fork is ambiguous. Discard the unused child and rebase once before
        // accepting any input. Never replay a prompt or wait for an idle gap.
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
            let result = self.open_transfer(entry, transfer, fork, review);
            self.lock()?.transferring = false;
            self.signal();
            if result? == Outcome::Moved {
                return Ok(());
            }
        }
        Err("New messages arrived during the move. Try moving control again.".into())
    }

    fn open_transfer(
        &self,
        entry: &Value,
        transfer: Transfer,
        fork: bool,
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
        let mut mailbox = None;
        let runtime = if fork {
            if !active {
                return Err(
                    "The original session has closed. Choose Move session to resume it.".into(),
                );
            }
            Some(Runtime::continue_from(
                &self.tool,
                &self.native,
                &folder.path,
                mode,
            )?)
        } else if active {
            if transfer.token.is_some() {
                return Ok(Outcome::Moved);
            }
            let attempt = if self.tool == "claude" {
                mailbox::Inbox::attach(&self.native, &folder.path).map(|inbox| {
                    mailbox = Some(inbox);
                    None
                })
            } else {
                Runtime::join(&self.native, &folder.path, mode)
                    .map(Some)
                    .or_else(|_| {
                        // A private app can keep the writer after Stop. Queue on
                        // that exact thread without subscribing as another writer.
                        mailbox::Inbox::queue(&self.native, &folder.path, &transfer.paths, mode)
                            .map(|inbox| {
                                mailbox = Some(inbox);
                                None
                            })
                    })
            };
            match attempt {
                Ok(joined) => joined,
                Err(_) => {
                    // Older clients may lack both transports. The release
                    // watcher resumes this ID without opening a second writer.
                    let mut state = self.lock()?;
                    if state.room != transfer.room || state.ending {
                        return Err("Sharing changed during the move.".into());
                    }
                    state.waiting = Some(Waiting::new(review, transfer.room));
                    state.moving = None;
                    return Ok(Outcome::Moved);
                }
            }
        } else {
            Some(Runtime::open_with_mode(
                &self.tool,
                Some(&self.native),
                &folder.path,
                mode.filter(|_| self.tool == "claude")
                    .map(live_runtime::InheritedMode::label),
            )?)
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
        let context = native::session_sources(&db, &self.scope.project, &self.native)?;
        let mut state = self.lock()?;
        if state.room != transfer.room
            || state.ending
            || state.waiting.as_ref().map(|w| w.token) != transfer.token
        {
            return Err("Sharing changed during the move. Try again.".into());
        }
        if self.inherited_mode(&restored.redacted_records) != transfer.mode
            || context
                .as_array()
                .into_iter()
                .flatten()
                .any(|id| !state.history.context.contains(id))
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
            state.history.context = refs;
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

// Called on an OS writer unlock, registry change, or once after arming to
// cover release during the initial connection attempt. Never retry on a timer.
pub(super) fn on_change(host: &Arc<Host>) {
    // A watcher can be dropped under the host lock during attachment.
    // Never block its filesystem callback on that same lock.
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
            if live_runtime::active(&host.tool, &host.native)? {
                return Ok(());
            }
            let result = host.connect_original(&waiting.review, false, Some(&waiting));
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
