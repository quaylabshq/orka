//! An independent client can read the durable queue and add input while the
//! original app owns the writer. Never resume the thread or start a turn here.
use super::*;
use crate::live_runtime::{valid_id, workspace, STALE, UNKNOWN};
use std::{path::PathBuf, sync::Mutex};

pub(crate) struct ExternalQueue {
    thread: String,
    root: PathBuf,
    target: Target,
    // Native enqueue is not idempotent by client ID. Reserve the ID before
    // writing and keep uncertain responses reserved until a transcript echo.
    pending: Mutex<Option<Pending>>,
}

struct Pending {
    id: String,
    receipt: Option<Receipt>,
}

#[derive(PartialEq, Eq)]
struct Target {
    path: PathBuf,
    provider: String,
    account: String,
    mode: &'static str,
}

struct Receipt {
    submission: String,
    digest: String,
}

impl Target {
    fn read(thread: &Value, id: &str, root: &Path, account: &Value) -> Result<Self> {
        let mode = account_mode(account);
        if mode == "Unknown"
            || thread["id"] != id
            || thread["status"]["type"] != "notLoaded"
            || thread["ephemeral"] != false
            || !matches!(
                thread["canAcceptDirectInput"],
                Value::Null | Value::Bool(true)
            )
            || !thread["parentThreadId"].is_null()
            || !thread["attachedToThreadId"].is_null()
            || !same_path(&thread["cwd"], root)
            || (!thread["environments"].is_null() && !shared::local_environment(thread, root))
        {
            return Err(MISMATCH.into());
        }
        let path = Path::new(thread["path"].as_str().ok_or(MISMATCH)?)
            .canonicalize()
            .map_err(|_| MISMATCH)?;
        if !path.is_file() {
            return Err(MISMATCH.into());
        }
        let provider = thread["modelProvider"]
            .as_str()
            .filter(|name| !name.is_empty())
            .ok_or(MISMATCH)?;
        Ok(Self {
            path,
            provider: provider.into(),
            account: auth_fingerprint(account),
            mode,
        })
    }
}

fn inspect(id: &str, root: &Path) -> Result<(Connection, Target)> {
    let home = native::codex_home()?;
    let session = Session::new(Protocol::Server, root.into(), Some(id));
    let mut c = handshake(session, private_pipe(root, &home)?, &home)?;
    let metadata = rpc(
        &mut c,
        "thread/read",
        json!({"threadId":id, "includeTurns":false}),
    )?;
    let account = read_account(&mut c)?;
    let target = Target::read(&metadata["thread"], id, root, &account)?;
    Ok((c, target))
}

fn excludes_thread(page: &Value, id: &str) -> bool {
    page["nextCursor"].is_null()
        && page["data"]
            .as_array()
            .is_some_and(|ids| ids.iter().all(|value| value.is_string() && value != id))
}

// A failed policy or checkout check on the shared server must never turn
// into permission to deliver to that same server through the stored queue.
fn require_private_writer(id: &str, root: &Path) -> Result<()> {
    let home = native::codex_home()?;
    if let Ok(pipe) = Pipe::shared(&home) {
        let mut session = Session::new(Protocol::Server, root.into(), None);
        session.joined = true;
        let mut c = handshake(session, pipe, &home)?;
        let loaded = rpc(&mut c, "thread/loaded/list", json!({"limit":1024}))?;
        if !excludes_thread(&loaded, id) {
            return Err(MISMATCH.into());
        }
    }
    if !active(id)? {
        return Err(MISMATCH.into());
    }
    Ok(())
}

impl Receipt {
    fn read(row: &Value) -> Result<Self> {
        let submission = row["id"].as_str().ok_or(MISMATCH)?;
        valid_id(submission)?;
        Ok(Self {
            submission: submission.into(),
            digest: crate::db::digest(row["input"].to_string().as_bytes()),
        })
    }

    fn matches(&self, row: &Value, id: &str) -> Result<bool> {
        if row["id"] != self.submission {
            return Ok(false);
        }
        // An edit from the original window now belongs to that window.
        if row["clientUserMessageId"] != id || Self::read(row)?.digest != self.digest {
            return Err(STALE.into());
        }
        Ok(true)
    }

    fn pending(&self, c: &mut Connection, id: &str) -> Result<bool> {
        let mut cursor = Value::Null;
        // Bound the number of pages and keep inline images below the pipe limit.
        for _ in 0..16 {
            let input = json!({"threadId":c.session.id,"limit":4,"cursor":cursor});
            let page = rpc(c, "thread/queue/list", input)?;
            for row in page["data"].as_array().ok_or(MISMATCH)? {
                match self.matches(row, id) {
                    Ok(true) => return Ok(true),
                    Ok(false) => {}
                    // The original window replaced the content. Our entry
                    // is gone and the replacement must never be withdrawn.
                    Err(error) if error == STALE => return Ok(false),
                    Err(error) => return Err(error),
                }
            }
            if page["nextCursor"].is_null() {
                return Ok(false);
            }
            if !page["nextCursor"].is_string() || page["nextCursor"] == cursor {
                break;
            }
            cursor = page["nextCursor"].clone();
        }
        Err(MISMATCH.into())
    }
}

impl ExternalQueue {
    pub(crate) fn attach(id: &str, root: &Path, paths: &[PathBuf]) -> Result<Self> {
        valid_id(id)?;
        let root = workspace(root)?;
        let (mut c, target) = inspect(id, &root)?;
        if !paths
            .iter()
            .any(|p| p.canonicalize().is_ok_and(|p| p == target.path))
        {
            return Err(MISMATCH.into());
        }
        // Older local servers may support reading history without durable input.
        let page = rpc(
            &mut c,
            "thread/queue/list",
            json!({"threadId":id,"limit":1}),
        )?;
        if !page["data"].is_array() {
            return Err(MISMATCH.into());
        }
        require_private_writer(id, &root)?;
        Ok(Self {
            thread: id.into(),
            root,
            target,
            pending: Mutex::default(),
        })
    }

    pub(crate) fn account_mode(&self) -> &'static str {
        self.target.mode
    }

    fn checked(&self) -> Result<Connection> {
        let (c, target) = inspect(&self.thread, &self.root)?;
        if target != self.target {
            return Err(MISMATCH.into());
        }
        Ok(c)
    }

    pub(crate) fn send(&self, text: &str, id: &str, images: &Images) -> Result<()> {
        valid_id(id)?;
        if text.trim().is_empty() || text.len() > 64 * 1024 || text.contains('\0') {
            return Err("Enter a shorter, non-empty message.".into());
        }
        let mut pending = self.pending.lock().map_err(|_| UNKNOWN)?;
        if pending.is_some() {
            return Err(STALE.into());
        }
        let mut c = self.checked()?;
        require_private_writer(&self.thread, &self.root)?;
        let reservation = pending.insert(Pending {
            id: id.to_owned(),
            receipt: None,
        });
        let row = enqueue(&mut c, text, id, images).map_err(|_| UNKNOWN)?;
        reservation.receipt = Some(Receipt::read(&row).map_err(|_| UNKNOWN)?);
        Ok(())
    }

    pub(crate) fn reserved(&self, id: &str) -> bool {
        self.pending
            .lock()
            .is_ok_and(|pending| pending.as_ref().is_some_and(|p| p.id == id))
    }

    pub(crate) fn delivered(&self, id: &str) {
        if let Ok(mut pending) = self.pending.lock() {
            if pending.as_ref().is_some_and(|p| p.id == id) {
                *pending = None;
            }
        }
    }

    pub(crate) fn is_pending(&self, id: &str) -> Result<bool> {
        let pending = self.pending.lock().map_err(|_| UNKNOWN)?;
        let Some(reservation) = pending.as_ref().filter(|p| p.id == id) else {
            return Ok(false);
        };
        reservation
            .receipt
            .as_ref()
            .ok_or(UNKNOWN)?
            .pending(&mut self.checked()?, id)
    }

    pub(crate) fn cancel(&self, id: &str) -> Result<()> {
        // Removal of our own pending input is also possible after writer exit.
        let mut pending = self.pending.lock().map_err(|_| UNKNOWN)?;
        let reservation = pending.as_ref().filter(|p| p.id == id).ok_or(STALE)?;
        let receipt = reservation.receipt.as_ref().ok_or(UNKNOWN)?;
        let mut c = self.checked()?;
        if !receipt.pending(&mut c, id)? {
            return Err(STALE.into());
        }
        let deleted = rpc(
            &mut c,
            "thread/queue/delete",
            json!({
                "threadId":self.thread,"queuedSubmissionId":receipt.submission
            }),
        )?;
        if deleted["deleted"] != true {
            return Err(STALE.into());
        }
        *pending = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_delivery_requires_the_same_local_thread_identity() {
        let root = tempfile::tempdir().unwrap();
        let transcript = tempfile::NamedTempFile::new_in(root.path()).unwrap();
        let id = Uuid::new_v4().to_string();
        let mut thread = json!({
            "id": id, "cwd": root.path(), "path": transcript.path(),
            "modelProvider":"local", "status":{"type":"notLoaded"},
            "ephemeral":false, "canAcceptDirectInput":null, "parentThreadId":null,
            "attachedToThreadId":null, "environments":null
        });
        let mut account = json!({"requiresOpenaiAuth":false});
        let read = |t: &Value, a: &Value| Target::read(t, &id, root.path(), a);
        let expected = read(&thread, &account).unwrap();
        assert!(read(&thread, &json!({})).is_err());
        for (field, value) in [
            ("id", json!("other")),
            ("cwd", json!(root.path().parent())),
            ("path", json!(root.path())),
            ("status", json!({"type":"active"})),
            ("modelProvider", Value::Null),
            ("parentThreadId", json!("parent")),
            ("attachedToThreadId", json!("attached")),
            ("environments", json!([{"environmentId":"other"}])),
            ("canAcceptDirectInput", json!(false)),
            ("ephemeral", json!(true)),
        ] {
            let mut invalid = thread.clone();
            invalid[field] = value;
            assert!(read(&invalid, &account).is_err(), "{field}");
        }
        account["userId"] = json!("another-user");
        assert!(read(&thread, &account).unwrap() != expected);
        account["userId"] = Value::Null;
        thread["modelProvider"] = json!("another-provider");
        assert!(read(&thread, &account).unwrap() != expected);
    }

    #[test]
    fn shared_membership_must_be_conclusively_excluded() {
        assert!(excludes_thread(&json!({"data":["a"]}), "b"));
        for page in [
            json!({"data":["a","b"]}),
            json!({"data":["a"],"nextCursor":"more"}),
            json!({"data":[null]}),
            json!({}),
        ] {
            assert!(!excludes_thread(&page, "b"));
        }
    }

    #[test]
    fn only_the_exact_unedited_queue_entry_can_be_cancelled() {
        let id = Uuid::new_v4().to_string();
        let mut row = json!({
            "id":Uuid::new_v4().to_string(),
            "clientUserMessageId":id,
            "input":[{"type":"text","text":"hello"},{"type":"image","url":"image-a"}]
        });
        let receipt = Receipt::read(&row).unwrap();
        assert!(receipt.matches(&row, &id).unwrap());
        assert!(receipt.matches(&row, "other").is_err());
        let mut duplicate = row.clone();
        duplicate["id"] = json!(Uuid::new_v4().to_string());
        assert!(!receipt.matches(&duplicate, &id).unwrap());
        row["input"][1]["url"] = json!("image-b");
        assert!(receipt.matches(&row, &id).is_err());
        row["id"] = json!("invalid");
        assert!(Receipt::read(&row).is_err());
    }
}
