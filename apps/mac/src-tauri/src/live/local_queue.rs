//! Unshared follow-ups live with the native host. They are never copied into
//! the room queue or retried after an ambiguous provider acknowledgement.
use super::*;
use live_runtime::images::Images;

#[derive(Default)]
pub(super) struct Queue(Vec<Prompt>);

struct Prompt {
    id: String,
    text: String,
    images: Images,
    revision: u64,
    failed: bool,
}

impl Queue {
    pub(super) fn rows(&self, owner: &str) -> Vec<Value> {
        self.0
            .iter()
            .map(|entry| {
                let status = if entry.failed { "failed" } else { "queued" };
                let mut row = json!({
                    "id":entry.id, "revision":entry.revision, "text":entry.text,
                    "authorId":owner, "authorName":"You", "status":status
                });
                entry.images.include(&mut row);
                row
            })
            .collect()
    }
    pub(super) fn pending(&self) -> bool {
        !self.0.is_empty()
    }
    fn change(&mut self, action: &str, input: &Value) -> Result<()> {
        let id = field(input, "id")?;
        let body = || -> Result<String> {
            let text = field(input, "text")?;
            if text.len() > 65536 || text.contains('\0') {
                return Err("Shorten the message.".into());
            }
            Ok(text.to_owned())
        };
        let attachments = || -> Result<Images> {
            let images = Images::parse(input)?;
            let total = self
                .0
                .iter()
                .filter(|c| c.id != id)
                .map(|c| c.images.size())
                .sum::<usize>();
            if total + images.size() > live_runtime::images::QUEUE_BYTES {
                return Err("Remove queued images or wait for pending prompts to finish.".into());
            }
            Ok(images)
        };
        if action == "local-queue" {
            let text = body()?;
            let images = attachments()?;
            Uuid::parse_str(id).map_err(|_| "Invalid prompt ID.")?;
            if self
                .0
                .iter()
                .any(|c| c.id == id && c.text == text && c.images == images)
            {
                return Ok(());
            }
            if self.0.len() >= 64 || self.0.iter().any(|c| c.id == id) {
                return Err("Check the local queue before trying again.".into());
            }
            self.0.push(Prompt {
                id: id.into(),
                text,
                images,
                revision: 1,
                failed: false,
            });
            return Ok(());
        }
        let stale = "The queue changed. Check the latest prompt.";
        let i = self
            .0
            .iter()
            .position(|c| c.id == id && input["revision"] == c.revision)
            .ok_or(stale)?;
        match action {
            "local-cancel" => {
                self.0.remove(i);
            }
            "local-edit" => {
                let text = body()?;
                if input.get("images").is_some() {
                    self.0[i].images = attachments()?;
                }
                self.0[i].text = text;
                self.0[i].revision += 1;
                self.0[i].failed = false;
            }
            "local-reorder" => {
                let next = match field(input, "direction")? {
                    "up" if i > 0 => i - 1,
                    "down" if i + 1 < self.0.len() => i + 1,
                    _ => return Err(stale.into()),
                };
                self.0[i].revision += 1;
                self.0[next].revision += 1;
                self.0.swap(i, next);
            }
            _ => return Err(stale.into()),
        }
        Ok(())
    }
    fn dispatch(&mut self, runtime: &Runtime, i: usize, turn: Option<&str>) -> Result<()> {
        let row = &mut self.0[i];
        if let Err(e) = runtime.send_with_images(&row.text, &row.id, turn, &row.images) {
            row.failed = true;
            row.revision += 1;
            return Err(e);
        }
        self.0.remove(i);
        Ok(())
    }
}

impl Host {
    pub(super) fn advance(&self) -> Result<()> {
        if !self.lock()?.outbox.pending() {
            return Ok(());
        }
        self.checked()?;
        let mut state = self.lock()?;
        if state.closed
            || state.room.is_some()
            || state.ending
            || state.outbox.0.first().is_none_or(|c| c.failed)
        {
            return Ok(());
        }
        let Some(runtime) = state.runtime.clone() else {
            return Ok(());
        };
        if runtime.snapshot()["state"] == "idle" {
            state.outbox.dispatch(&runtime, 0, None)?;
        }
        Ok(())
    }
    pub(super) fn queued(&self, action: &str, input: &Value) -> Result<Value> {
        let mut state = self.lock()?;
        let runtime = state
            .runtime
            .clone()
            .ok_or("Move control to this Mac first.")?;
        if state.closed || state.room.is_some() || state.ending {
            return Err("Reopen the session before sending.".into());
        }
        if action == "local-steer" {
            let i = state
                .outbox
                .0
                .iter()
                .position(|c| c.id == input["id"] && c.revision == input["revision"] && !c.failed)
                .ok_or("The prompt changed.")?;
            state
                .outbox
                .dispatch(&runtime, i, Some(field(input, "turnId")?))?;
        } else {
            state.outbox.change(action, input)?;
            drop(state);
            // Completion may have raced with the renderer's queue action.
            let _ = self.advance();
        }
        Ok(json!({"ok":true}))
    }
}

#[test]
fn private_prompts_are_ordered_and_revision_checked() {
    let mut queue = Queue::default();
    let a = json!({"id":Uuid::new_v4().to_string(),"text":"first","revision":1});
    let b = json!({"id":Uuid::new_v4().to_string(),"text":"second","revision":1,"direction":"up"});
    for v in [&a, &b, &b] {
        queue.change("local-queue", v).unwrap();
    }
    assert_eq!(queue.rows("me").len(), 2);
    queue.change("local-reorder", &b).unwrap();
    assert_eq!(queue.rows("me")[0]["text"], "second");
    assert!(queue.change("local-cancel", &a).is_err());
    queue
        .change(
            "local-edit",
            &json!({"id":b["id"],"text":"revised","revision":2}),
        )
        .unwrap();
    assert_eq!(queue.rows("me")[0]["text"], "revised");
    queue
        .change("local-cancel", &json!({"id":b["id"],"revision":3}))
        .unwrap();
    assert_eq!(queue.rows("me")[0]["text"], "first");
}

#[test]
fn images_follow_the_revision_and_can_be_removed() {
    let mut queue = Queue::default();
    let id = Uuid::new_v4().to_string();
    let original = json!({"id":id,"text":"review","images":[live_runtime::images::PIXEL]});
    queue.change("local-queue", &original).unwrap();
    queue.change("local-queue", &original).unwrap();
    assert_eq!(queue.rows("me").len(), 1);
    assert!(queue
        .change("local-queue", &json!({"id":id,"text":"review"}))
        .is_err());
    let edit = json!({"id":id,"revision":1,"text":"updated"});
    queue.change("local-edit", &edit).unwrap();
    assert_eq!(queue.rows("me")[0]["images"], original["images"]);
    let mut clear = json!({"id":id,"revision":2,"text":"replaced","images":["/private/image"]});
    assert!(queue.change("local-edit", &clear).is_err());
    assert_eq!(queue.rows("me")[0]["text"], "updated");
    assert_eq!(queue.rows("me")[0]["images"], original["images"]);
    clear["images"] = json!([]);
    queue.change("local-edit", &clear).unwrap();
    assert!(queue.rows("me")[0].get("images").is_none());
}
