//! An inbox belongs to the existing native window. Its persisted transcript
//! remains the only source of session history, including messages we submit.
use super::*;
use crate::{session_presentation, session_translation};
use live_runtime::peer::{self, Peer};
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub(super) struct Inbox {
    recipient: Peer,
    // Match only our own submissions within this room generation. Do not
    // attribute an arbitrary command ID found in a project transcript.
    sent: HashMap<String, (String, Option<String>)>,
    pub(super) claim: Option<(String, Option<Instant>)>,
}

impl Inbox {
    pub(super) fn attach(id: &str, root: &Path) -> Result<Self> {
        Ok(Self {
            recipient: Peer::attach(id, root)?,
            sent: HashMap::new(),
            claim: None,
        })
    }

    pub(super) fn snapshot(&self, observed: bool) -> Value {
        if !observed {
            // Publish the final transcript before ending the room. No new
            // input is allowed once the original writer is gone.
            return json!({"control":"watch","state":"idle"});
        }
        json!({"connection":"peer","control":"redirect","accountMode":"Local",
               "pendingDelivery":self.sent.values().any(|(_, room)| room.is_none()),
               "state":"idle"})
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
            if sent_to.as_deref() == room
                && row["text"]
                    .as_str()
                    .is_some_and(|t| db::digest(t.as_bytes()) == *digest)
            {
                row["commandId"] = json!(id);
                self.sent.remove(id);
            }
        }
    }
}

impl State {
    pub(super) fn deliver_to_inbox(&mut self, id: &str, text: &str, request: &Value) -> Result<()> {
        if !self.history.observed
            || self.ending
            || !request["turnId"].is_null()
            || live_runtime::images::Images::parse(request)?.size() != 0
        {
            return Err(
                "Send text to the original session. Manage attachments and interruptions there."
                    .into(),
            );
        }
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
        inbox.recipient.send(text, id)?;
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
        Ok(())
    }
}

// Native inbox messages are hidden metadata. Reveal only the submitted body
// in time order. Never render the helper's instructions or native sender path.
pub(super) fn conversation(records: &[Value], native: &str) -> Vec<Value> {
    let mut messages = session_translation::indexed_messages(records)
        .into_iter()
        .filter_map(|(i, m)| {
            session_presentation::readable(m)
                .map(|(role, text)| (i, json!({"role":role,"text":transcript::redact(&text)})))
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
