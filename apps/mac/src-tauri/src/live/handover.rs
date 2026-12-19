//! While a provider is starting, the room can keep its lease and serve the
//! frozen prefix. The original writer stays untouched on success or failure.
use super::*;
use crate::{local_resources, native, session_presentation};
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Moved,
    Advanced,
}

fn advanced(saved: &[Value], actual: &[session_presentation::Message]) -> Result<bool> {
    if actual.len() < saved.len()
        || actual.iter().zip(saved).any(|(row, known)| {
            row.role != known["role"] || transcript::redact(&row.text) != known["text"]
        })
    {
        return Err("Session history changed. Review the session and try again.".into());
    }
    Ok(actual.len() > saved.len())
}

struct Transfer {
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

    pub(super) fn takeover(&self, review: &str, allow_continuation: bool) -> Result<()> {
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
                    || state.transferring
                    || state.ending
                    || state.room != room
                {
                    return Err("Control is already changing.".into());
                }
                Review::check(review, &self.id, &state, &state.preview()?)?;
                let transfer = Transfer {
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
            let result = self.open_transfer(entry, transfer, allow_continuation);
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
        allow_continuation: bool,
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
        let active = live_runtime::active(&self.tool, &self.native)?
            || native::active_for_resume(&db, &self.native, &self.tool, &transfer.paths);
        if active && !allow_continuation {
            return Err("Choose Move control to continue from the saved messages.".into());
        }
        let mode = transfer.mode.as_ref();
        let runtime = if active {
            Runtime::continue_from(&self.tool, &self.native, &folder.path, mode)
        } else {
            Runtime::open_with_mode(
                &self.tool,
                Some(&self.native),
                &folder.path,
                mode.filter(|_| self.tool == "claude")
                    .map(live_runtime::InheritedMode::label),
            )
        };
        let runtime = match runtime {
            Ok(runtime) => runtime,
            Err(_)
                if allow_continuation
                    && live_runtime::active(&self.tool, &self.native)? != active =>
            {
                return Ok(Outcome::Advanced);
            }
            Err(error) => return Err(error),
        };
        if (runtime.native_id() == self.native) == active {
            return Err("The provider opened an unexpected session.".into());
        }
        let (db, project) = self.checked()?;
        let restored = local_resources::live_session(&db, &project, entry)?;
        let actual = session_presentation::conversation_messages(&restored.redacted_records);
        let context = native::session_sources(&db, &self.scope.project, &self.native)?;
        let mut state = self.lock()?;
        if state.room != transfer.room || state.ending {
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
        if advanced(&state.history.messages, &actual)? {
            return Ok(Outcome::Advanced);
        }
        if active {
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
        state.history.observed = false;
        state.runtime = Some(Arc::new(runtime));
        Ok(Outcome::Moved)
    }
}

#[test]
fn a_reply_saved_during_startup_requires_a_fresh_boundary() {
    let saved = [json!({"role":"user","text":"Run the checks"})];
    let mut rows = vec![session_presentation::Message {
        index: 0,
        role: "user",
        text: "Run the checks".into(),
    }];
    assert_eq!(advanced(&saved, &rows), Ok(false));
    rows.push(session_presentation::Message {
        index: 1,
        role: "assistant",
        text: "All passed".into(),
    });
    assert_eq!(advanced(&saved, &rows), Ok(true));
    rows[0].text = "Rewritten".into();
    assert!(advanced(&saved, &rows).is_err());
    assert!(advanced(&saved, &[]).is_err());
}
