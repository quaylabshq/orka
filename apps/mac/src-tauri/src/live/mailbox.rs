//! An inbox belongs to the existing native window. Its persisted transcript
//! remains the only source of session history, including messages we submit.
use super::*;
use crate::{session_presentation, session_translation};
use live_runtime::{
    images::Images,
    peer::{self, Peer},
    ExternalQueue, InheritedMode,
};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

enum Recipient {
    Peer(Peer),
    Queue {
        writer: Box<ExternalQueue>,
        reviewed: InheritedMode,
        paused: bool,
    },
}

pub(super) struct Inbox {
    recipient: Recipient,
    // Match only our own submissions within this room generation. Do not
    // attribute an arbitrary command ID found in a project transcript.
    sent: HashMap<String, (String, Option<String>)>,
    pub(super) claim: Option<(String, Option<Instant>)>,
}

impl Inbox {
    pub(super) fn attach(id: &str, root: &Path) -> Result<Self> {
        Ok(Self {
            recipient: Recipient::Peer(Peer::attach(id, root)?),
            sent: HashMap::new(),
            claim: None,
        })
    }

    pub(super) fn queue(
        id: &str,
        root: &Path,
        paths: &[PathBuf],
        mode: Option<&InheritedMode>,
    ) -> Result<Self> {
        let Some(reviewed @ InheritedMode::Server(_)) = mode else {
            return Err("Cannot verify the original session’s access.".into());
        };
        let writer = Box::new(ExternalQueue::attach(id, root, paths)?);
        Ok(Self {
            recipient: Recipient::Queue {
                writer,
                reviewed: reviewed.clone(),
                paused: false,
            },
            sent: HashMap::new(),
            claim: None,
        })
    }

    pub(super) fn is_queue(&self) -> bool {
        matches!(self.recipient, Recipient::Queue { .. })
    }

    pub(super) fn pending_queue(&self) -> bool {
        self.is_queue() && !self.sent.is_empty()
    }

    pub(super) fn stopped_id(&self) -> Option<&str> {
        match &self.recipient {
            Recipient::Queue { paused: true, .. } => self.sent.keys().next().map(String::as_str),
            _ => None,
        }
    }

    fn resume(
        &self,
        id: &str,
        room: Option<&str>,
        mode: Option<&InheritedMode>,
    ) -> Result<Runtime> {
        let Recipient::Queue {
            writer, reviewed, ..
        } = &self.recipient
        else {
            return Err("No local queue.".into());
        };
        if Some(reviewed) != mode
            || self.stopped_id() != Some(id)
            || self.sent[id].1.as_deref() != room
        {
            return Err("The session changed while the message was waiting.".into());
        }
        writer.resume_stopped(id, reviewed)
    }

    pub(super) fn note_turn(&mut self, records: &[Value]) {
        if let Recipient::Queue { paused, .. } = &mut self.recipient {
            *paused = interrupted(records);
        }
    }

    pub(super) fn cancel_pending(&mut self, room: Option<&str>) -> Result<()> {
        let Recipient::Queue { writer, .. } = &self.recipient else {
            return Err("This session manages its own messages.".into());
        };
        let Some((id, (_, target))) = self.sent.iter().next() else {
            return Err("The message has already left the queue.".into());
        };
        if target.as_deref() != room {
            return Err("The session has changed.".into());
        }
        let result = writer.cancel(id);
        if result.is_err() {
            // A native edit or removal can race the Cancel button. Never
            // delete a replacement or report success if dispatch won.
            if writer.is_pending(id) != Ok(false) {
                return result;
            }
            writer.delivered(id);
        }
        self.sent.clear();
        self.claim = None;
        result.map_err(|_| {
            "This message has left the original queue. Check the conversation before resending."
                .into()
        })
    }

    pub(super) fn resolve_queue(&mut self, id: &str, room: &str, failed: bool) -> Result<()> {
        let Recipient::Queue { writer, .. } = &self.recipient else {
            return Ok(());
        };
        if !self
            .sent
            .get(id)
            .is_some_and(|(_, target)| target.as_deref() == Some(room))
        {
            return Ok(());
        }
        if failed && writer.is_pending(id)? {
            return self.cancel_pending(Some(room));
        }
        writer.delivered(id);
        self.sent.remove(id);
        self.claim = None;
        Ok(())
    }

    pub(super) fn still_queued(&self, id: &str) -> Result<bool> {
        match &self.recipient {
            Recipient::Queue { writer, .. } if self.sent.contains_key(id) => writer.is_pending(id),
            _ => Ok(false),
        }
    }

    pub(super) fn snapshot(&self, observed: bool) -> Value {
        if !observed && self.stopped_id().is_none() {
            // Publish the final transcript before ending the room. No new
            // input is allowed once the original writer is gone.
            return json!({"control":"watch","state":"idle"});
        }
        let (channel, account, paused) = match &self.recipient {
            Recipient::Peer(_) => ("peer", "Local", false),
            Recipient::Queue { writer, paused, .. } => ("queue", writer.account_mode(), *paused),
        };
        json!({"connection":channel,"control":"redirect","accountMode":account,
               "pendingDelivery":!self.sent.is_empty(), "deliveryPaused":paused, "state":"idle"})
    }

    // The filesystem can notify between the user row and its receipt.
    // Leave only that new tail unpublished until the next complete record.
    pub(super) fn incomplete_tail(&self, records: &[Value], row: &Value) -> bool {
        self.pending_queue()
            && row["role"] == "user"
            && row["delivery"].is_null()
            && records
                .last()
                .is_some_and(|r| r["type"] == "response_item" && r["payload"]["role"] == "user")
            && row["text"].as_str().is_some_and(|text| {
                let digest = db::digest(text.as_bytes());
                self.sent.values().any(|(expected, _)| *expected == digest)
            })
    }

    pub(super) fn match_delivery(&mut self, rows: &mut [Value], room: Option<&str>) {
        for row in rows {
            let Some(id) = row.as_object_mut().and_then(|m| m.remove("delivery")) else {
                continue;
            };
            let Some(id) = id.as_str() else { continue };
            let Some((digest, sent_to)) = self.sent.get(id) else {
                continue;
            };
            if sent_to.as_deref() != room {
                continue;
            }
            if row["text"]
                .as_str()
                .is_some_and(|t| db::digest(t.as_bytes()) == *digest)
            {
                row["commandId"] = json!(id);
            } else if !self.is_queue() {
                continue;
            }
            // An edited or redacted submission has left the queue too,
            // but only an exact match can carry the sender's attribution.
            self.sent.remove(id);
            if let Recipient::Queue { writer, .. } = &self.recipient {
                writer.delivered(id);
            }
        }
    }
}

impl Host {
    // A queued prompt is the only reason to reacquire a stopped thread.
    // Keep cancellation, close and a competing release notification serialized.
    pub(super) fn resume_stopped(self: &Arc<Self>, room: Option<&str>, id: &str) -> Result<bool> {
        self.refresh(true)?;
        let mut state = self.lock()?;
        if state.closed
            || state.ending
            || state.room.as_deref() != room
            || state.stopped_id() != Some(id)
        {
            return Ok(false);
        }
        let inbox = state.mailbox.as_ref().ok_or("No waiting message.")?;
        let runtime = inbox.resume(id, room, state.history.mode.as_ref())?;
        state.mailbox = None;
        state.runtime = Some(Arc::new(runtime));
        state.released = false;
        state.history.observed = false;
        state.resumed = room.map(|_| id.to_string());
        drop(state);
        events::observe(self)?;
        events::tell(&self.scope, "catalog");
        self.signal();
        Ok(true)
    }
}

impl State {
    pub(super) fn stopped_id(&self) -> Option<&str> {
        self.mailbox.as_ref().and_then(Inbox::stopped_id)
    }

    pub(super) fn deliver_to_inbox(&mut self, id: &str, text: &str, request: &Value) -> Result<()> {
        if !self.history.observed || self.ending || !request["turnId"].is_null() {
            return Err("Manage interruptions in the original session.".into());
        }
        let images = Images::parse(request)?;
        let inbox = self
            .mailbox
            .as_mut()
            .ok_or("Reconnect to the original session.")?;
        if inbox.sent.contains_key(id)
            || inbox.sent.len() >= 64
            || self.history.messages.iter().any(|m| m["commandId"] == id)
        {
            return Err("Check pending messages in the original session.".into());
        }
        let mut result = Ok(());
        match &inbox.recipient {
            Recipient::Peer(peer) => {
                if images.size() != 0 {
                    return Err("Send images in the original session.".into());
                }
                peer.send(text, id)?;
            }
            Recipient::Queue {
                writer,
                reviewed,
                paused,
            } => {
                if !inbox.sent.is_empty() {
                    return Err("The previous message is still in the original queue.".into());
                }
                if self.history.mode.as_ref() != Some(reviewed) {
                    return Err(
                        "Access changed in the original session. Review it before moving again."
                            .into(),
                    );
                }
                result = writer.send(text, id, &images, *paused);
                // A lost response is not evidence that enqueue failed.
                // Retain its identity for the echo, and never retry it.
                if result.is_err() && !writer.reserved(id) {
                    return result;
                }
            }
        }
        inbox.sent.insert(
            id.to_owned(),
            (db::digest(text.as_bytes()), self.room.clone()),
        );
        if self.room.is_some() {
            inbox.claim = Some((
                id.to_owned(),
                Some(Instant::now() + Duration::from_secs(15)),
            ));
        }
        result
    }
}

// A native interruption pauses automatic delivery even though the writer
// still owns the session. A later turn resumes automatic delivery.
fn interrupted(records: &[Value]) -> bool {
    records
        .iter()
        .rev()
        .filter(|r| r["type"] == "event_msg")
        .find_map(|r| {
            let event = &r["payload"];
            match event["type"].as_str()? {
                "turn_aborted" => Some(event["reason"] == "interrupted"),
                "task_started" | "task_complete" => Some(false),
                _ => None,
            }
        })
        .unwrap_or(false)
}

// The visible response and its native item-completed mirror describe one
// message. Only the latter carries the client-assigned submission ID.
fn queue_id<'a>(records: &'a [Value], index: usize, native: &str) -> Option<&'a str> {
    let record = &records[index];
    let event = if record["type"] == "response_item" {
        if record["payload"]["role"] != "user" {
            return None;
        }
        let next = records.get(index + 1)?;
        if next["type"] != "event_msg" {
            return None;
        }
        let event = &next["payload"];
        let turn = &record["payload"]["internal_chat_message_metadata_passthrough"]["turn_id"];
        if !turn.is_string() || *turn != event["turn_id"] {
            return None;
        }
        event
    } else if record["type"] == "event_msg" {
        &record["payload"]
    } else {
        return None;
    };
    if event["type"] != "item_completed"
        || event["thread_id"] != native
        || event["item"]["type"] != "UserMessage"
    {
        return None;
    }
    event["item"]["client_id"].as_str()
}

// Native inbox messages are hidden metadata. Reveal only the submitted body
// in time order. Never render the helper's instructions or native sender path.
pub(super) fn conversation(records: &[Value], native: &str) -> Vec<Value> {
    let mut messages = session_translation::indexed_messages(records)
        .into_iter()
        .filter_map(|(i, m)| {
            session_presentation::readable(m).map(|(role, text)| {
                let mut row = json!({"role":role,"text":transcript::redact(&text)});
                if role == "user" {
                    if let Some(id) = queue_id(records, i, native) {
                        row["delivery"] = json!(id);
                    }
                }
                (i, row)
            })
        })
        .collect::<Vec<_>>();
    let ordinary = messages.len();
    for (i, record) in records.iter().enumerate() {
        if record["sessionId"] != native || record["isSidechain"] == true {
            continue;
        }
        if let Some((id, body)) = peer::parse(record) {
            messages.push((
                i,
                json!({"role":"user","text":transcript::redact(body),"delivery":id}),
            ));
        }
    }
    if ordinary != messages.len() {
        messages.sort_unstable_by_key(|(i, _)| *i)
    }
    messages.into_iter().map(|(_, m)| m).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delivery_requires_the_same_user_turn_and_thread() {
        let mut records = [
            json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"again"}],"internal_chat_message_metadata_passthrough":{"turn_id":"first"}}}),
            json!({"type":"event_msg","payload":{"type":"item_completed","thread_id":"original","turn_id":"first","item":{"type":"UserMessage","client_id":"receipt","content":[{"type":"text","text":"again"}]}}}),
        ];
        assert_eq!(queue_id(&records[..1], 0, "original"), None);
        assert_eq!(queue_id(&records, 0, "other"), None);
        assert_eq!(queue_id(&records, 0, "original"), Some("receipt"));
        assert_eq!(
            conversation(&records, "original"),
            vec![json!({"role":"user","text":"again","delivery":"receipt"})]
        );
        records[0]["payload"]["role"] = json!("assistant");
        assert_eq!(queue_id(&records, 0, "original"), None);
        records[0]["payload"]["role"] = json!("user");
        records[1]["payload"]["turn_id"] = json!("second");
        assert_eq!(queue_id(&records, 0, "original"), None);
    }

    #[test]
    fn only_an_interruption_without_a_later_turn_pauses_delivery() {
        let stopped =
            json!({"type":"event_msg","payload":{"type":"turn_aborted","reason":"interrupted"}});
        let rows = [
            stopped,
            json!({"type":"response_item"}),
            json!({"type":"event_msg","payload":{"type":"task_started"}}),
        ];
        assert!(!interrupted(&[]));
        assert!(interrupted(&rows[..2]));
        assert!(!interrupted(&rows));
    }

    #[test]
    fn metadata_does_not_become_a_prompt() {
        let records = [
            json!({"type":"user","message":{"role":"user","content":"Hello"}}),
            json!({"type":"user","sessionId":"session","isMeta":true,"origin":{"kind":"peer","body":"private"},"message":{"role":"user","content":"hidden"}}),
        ];
        assert_eq!(
            conversation(&records, "session"),
            vec![json!({"role":"user","text":"Hello"})]
        );
    }
}
