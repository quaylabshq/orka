//! Checkout-scoped, read-only native discovery. A listing is a hint. Reopen
//! and validate the selected transcript prefix before returning any dialogue.
use crate::{
    error::{Error, Result},
    files, layout, paths,
};
use chrono::{DateTime, SecondsFormat, Utc};
use orka_sync::{
    native_session,
    session_dialogue::{self, Candidates, View},
    session_lines::{next_line, Line},
    session_redaction::{without_hook_context, SessionRedactor},
    session_titles::{name_line, redacted_title, request_line},
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File, Metadata},
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};
use uuid::Uuid;

const MULTIPART: &str = "The CLI can’t verify the complete history of this multipart session. Open it in the desktop app or choose a single-file session.";
const CHANGED: &str = "The session changed. Preview it again before creating a handoff.";
const INVALID: &str =
    "The session contains inconsistent or unreadable records. Choose another session.";
const TOO_LARGE: &str = "The conversation is too large for a handoff.";
const LIST_WINDOW: u64 = 256 * 1024;

pub(super) struct Session {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) source: String,
    pub(super) branch: Option<String>,
    pub(super) size: u64,
    pub(super) updated_at: String,
    pub(super) title_index_bytes: u64,
    path: PathBuf,
    stamp: Stamp,
    rollout_home: Option<PathBuf>,
}

pub(super) struct Dialogue {
    pub(super) turns: Vec<Value>,
    pub(super) redactions: usize,
    pub(super) omitted: usize,
    pub(super) revision: String,
    pub(super) complete_bytes: u64,
}

#[derive(PartialEq, Eq)]
struct Stamp {
    length: u64,
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64),
}

impl Stamp {
    fn same_or_appended(&self, later: &Self) -> bool {
        #[cfg(unix)]
        if self.identity != later.identity {
            return false;
        }
        self == later || later.length > self.length
    }
}

fn stamp(metadata: Metadata) -> io::Result<Stamp> {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    if !metadata.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(unix)]
    if metadata.nlink() != 1 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(windows)]
    if std::os::windows::fs::MetadataExt::file_attributes(&metadata) & 0x400 != 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(Stamp {
        length: metadata.len(),
        modified: metadata.modified()?,
        #[cfg(unix)]
        identity: (metadata.dev(), metadata.ino()),
    })
}

fn open(path: &Path) -> Result<(BufReader<File>, Stamp)> {
    let before = fs::symlink_metadata(path)
        .and_then(stamp)
        .map_err(|_| CHANGED)?;
    #[cfg(unix)]
    let file = {
        use rustix::fs::{open, openat, Mode, OFlags};
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        let mut dir = open("/", flags | OFlags::DIRECTORY, Mode::empty()).map_err(|_| CHANGED)?;
        let mut parts = path.components();
        if parts.next() != Some(Component::RootDir) {
            return Err(CHANGED.into());
        }
        let name = parts.next_back().ok_or(CHANGED)?;
        for part in parts {
            let Component::Normal(part) = part else {
                return Err(CHANGED.into());
            };
            dir = openat(&dir, part, flags | OFlags::DIRECTORY, Mode::empty())
                .map_err(|_| CHANGED)?;
        }
        File::from(
            openat(
                &dir,
                name.as_os_str(),
                flags | OFlags::NONBLOCK | OFlags::NOCTTY,
                Mode::empty(),
            )
            .map_err(|_| CHANGED)?,
        )
    };
    #[cfg(not(unix))]
    let file = {
        files::check_existing_directory(
            path.ancestors().last().ok_or(CHANGED)?,
            path.parent().ok_or(CHANGED)?,
        )?;
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::custom_flags(
            &mut options,
            windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT,
        );
        options.open(path).map_err(|_| CHANGED)?
    };
    let opened = file.metadata().and_then(stamp).map_err(|_| CHANGED)?;
    if !before.same_or_appended(&opened) {
        return Err(CHANGED.into());
    }
    Ok((BufReader::with_capacity(64 * 1024, file), opened))
}

pub(super) fn list(root: &Path) -> Result<Vec<Session>> {
    list_with_boundary(root, None, None)
}

pub(super) fn list_reviewed(
    root: &Path,
    id: &str,
    bytes: u64,
    title_index_bytes: u64,
) -> Result<Vec<Session>> {
    list_with_boundary(root, Some((id, bytes)), Some(title_index_bytes))
}

fn list_with_boundary(
    root: &Path,
    reviewed: Option<(&str, u64)>,
    title_index_bytes: Option<u64>,
) -> Result<Vec<Session>> {
    let home = paths::home()?;
    let rollouts = std::env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".codex"));
    list_in(
        root,
        &layout::claude_home()?,
        &rollouts,
        reviewed,
        title_index_bytes,
    )
}

fn list_in(
    root: &Path,
    projects: &Path,
    rollouts: &Path,
    reviewed: Option<(&str, u64)>,
    title_index_bytes: Option<u64>,
) -> Result<Vec<Session>> {
    for home in [projects, rollouts] {
        if !home.is_absolute()
            || home.parent().is_none()
            || home.components().any(|p| p == Component::ParentDir)
        {
            return Err(Error::usage(
                "The configured session home must be an absolute folder.",
            ));
        }
    }
    let mut sessions = Vec::new();
    // Long and non-BMP names can differ between native and older layouts.
    let encoded = projects
        .join("projects")
        .join(super::share::claude_project_name(root, true));
    let legacy = native_session::claude_directory(projects, root);
    discover(root, &encoded, "claude", &[], reviewed, &mut sessions)?;
    if encoded != legacy && legacy.file_name().is_some_and(|name| name.len() <= 255) {
        discover(root, &legacy, "claude", &[], reviewed, &mut sessions)?;
    }
    let start = sessions.len();
    discover(
        root,
        &rollouts.join("sessions"),
        "codex",
        &[4, 2, 2],
        reviewed,
        &mut sessions,
    )?;
    // A replacement and its predecessor have the same ID. Keep a single
    // selector so choosing it reports the history error instead of asking
    // for the same ID again. The file cannot be read until verified unique.
    sessions[start..].sort_by(|a, b| a.id.cmp(&b.id).then(a.path.cmp(&b.path)));
    sessions.dedup_by(|a, b| a.source == "codex" && b.source == "codex" && a.id == b.id);
    for session in &mut sessions[start..] {
        session.rollout_home = Some(rollouts.to_owned());
    }
    indexed_names(
        &rollouts.join("session_index.jsonl"),
        &mut sessions,
        title_index_bytes,
    );
    sessions.sort_by(|a, b| {
        b.stamp
            .modified
            .cmp(&a.stamp.modified)
            .then(a.id.cmp(&b.id))
    });
    Ok(sessions)
}

// The optional index records renames separately from the rollout. Apply only
// entries for IDs already matched to this checkout, in append order.
fn indexed_names(path: &Path, sessions: &mut [Session], boundary: Option<u64>) {
    let mut matched: HashMap<_, _> = sessions
        .iter_mut()
        .filter(|s| s.source == "codex")
        .map(|s| (s.id.as_str(), &mut s.title))
        .collect();
    if matched.is_empty() {
        return;
    }
    let Ok((mut reader, stamp)) = open(path) else {
        return;
    };
    let length = boundary.unwrap_or(stamp.length).min(stamp.length);
    let mut bytes = Vec::new();
    let mut offset = 0;
    let mut complete_bytes = 0;
    while let Ok(Line::Record) = next_line(&mut reader, &mut bytes, &mut offset, length, &|| Ok(()))
    {
        complete_bytes = offset;
        let Ok(mut entry) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        let Some(title) = entry["id"].as_str().and_then(|id| matched.get_mut(id)) else {
            continue;
        };
        without_hook_context(&mut entry);
        if let Some(name) = entry["thread_name"]
            .as_str()
            .and_then(|s| redacted_title(s, name_line))
        {
            **title = name.chars().filter(|c| !c.is_control()).collect();
        }
    }
    for session in sessions.iter_mut().filter(|s| s.source == "codex") {
        session.title_index_bytes = complete_bytes;
    }
}

// A replacement keeps the thread ID before an underscore. Its trailing
// nonce may itself be a UUID. Compressed segments also count as siblings.
fn rollout_id(name: &str) -> Option<&str> {
    let stem = name
        .strip_suffix(".zst")
        .unwrap_or(name)
        .strip_suffix(".jsonl")?;
    for end in stem
        .match_indices('_')
        .map(|(end, _)| end)
        .chain([stem.len()])
    {
        for width in [36, 32] {
            let Some(start) = end.checked_sub(width) else {
                continue;
            };
            if start != 0 && stem.as_bytes()[start - 1] != b'-' {
                continue;
            }
            if let Some(id) = stem
                .get(start..end)
                .filter(|id| Uuid::parse_str(id).is_ok())
            {
                return Some(id);
            }
        }
    }
    None
}

// A session can be replaced after listing or review. Inspect filenames only,
// including archived and compressed histories. Never follow directory links
// or assume that the latest timestamp selects the current generation.
fn verify_single_rollout(session: &Session) -> Result<()> {
    let Some(home) = &session.rollout_home else {
        return Ok(());
    };
    let thread = Uuid::parse_str(&session.id).map_err(|_| INVALID)?;
    let mut pending = vec![home.join("sessions"), home.join("archived_sessions")];
    while let Some(dir) = pending.pop() {
        match fs::symlink_metadata(&dir) {
            Err(e) if e.kind() == io::ErrorKind::NotFound && dir.parent() == Some(home) => continue,
            Ok(m) if m.is_dir() => (),
            _ => return Err(MULTIPART.into()),
        }
        files::check_existing_directory(dir.ancestors().last().ok_or(INVALID)?, &dir)?;
        for entry in fs::read_dir(&dir).map_err(|_| MULTIPART)? {
            let entry = entry.map_err(|_| MULTIPART)?;
            let kind = entry.file_type().map_err(|_| MULTIPART)?;
            if kind.is_dir() {
                pending.push(entry.path());
            } else if entry.path() != session.path
                && rollout_id(&entry.file_name().to_string_lossy())
                    .is_some_and(|id| Uuid::parse_str(id) == Ok(thread))
            {
                return Err(MULTIPART.into());
            }
        }
    }
    Ok(())
}

// Only the encoded checkout folder, active history root, and the usual
// year/month/day tree are eligible for discovery.
fn discover(
    root: &Path,
    dir: &Path,
    source: &str,
    date: &[usize],
    reviewed: Option<(&str, u64)>,
    out: &mut Vec<Session>,
) -> Result<()> {
    if !dir
        .try_exists()
        .map_err(|_| "Can't inspect the local session folder.")?
    {
        return Ok(());
    }
    files::check_existing_directory(dir.ancestors().last().ok_or(INVALID)?, dir)?;
    for entry in fs::read_dir(dir).map_err(|_| "Can't read the local session folder.")? {
        let entry = entry.map_err(|_| "Can't inspect a local session file.")?;
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if let Some((width, rest)) = date.split_first() {
            if kind.is_dir()
                && name.len() == *width
                && name.as_bytes().iter().all(u8::is_ascii_digit)
            {
                discover(root, &entry.path(), source, rest, reviewed, out)?;
            }
            if date.len() != 3 || !kind.is_file() {
                continue;
            }
        }
        let Some(stem) = name.strip_suffix(".jsonl").filter(|_| kind.is_file()) else {
            continue;
        };
        let id = if source == "codex" {
            let Some(id) = name.strip_prefix("rollout-").and_then(rollout_id) else {
                continue;
            };
            id
        } else {
            stem
        };
        if id.len() != 36 || !Uuid::parse_str(id).is_ok_and(|id| !id.is_nil()) {
            continue;
        }
        let boundary = match reviewed {
            Some((expected, bytes)) if id == expected => Some(bytes),
            Some(_) => continue,
            None => None,
        };
        if let Some(item) = describe(root, entry.path(), source, id, boundary) {
            out.push(item);
        }
    }
    Ok(())
}

#[derive(Default)]
struct Header {
    matched: bool,
    inherited: bool,
    ordinal: Option<u64>,
    branch: Option<String>,
}

// The initial cwd identifies a checkout. A later shell can cd within it.
// Old subfolders can have disappeared. Check the remaining path for links.
fn matches_checkout(root: &Path, cwd: &Path, identified: bool) -> bool {
    if cwd == root {
        return true;
    }
    if !identified
        || !cwd.starts_with(root)
        || cwd.components().any(|part| part == Component::ParentDir)
    {
        return false;
    }
    for path in cwd.ancestors().take_while(|path| *path != root) {
        match fs::symlink_metadata(path) {
            Ok(_) => return files::check_existing_directory(root, path).is_ok(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return false,
        }
    }
    true
}

impl Header {
    fn validate(&mut self, record: &Value, root: &Path, source: &str, id: &str) -> Result<()> {
        let kind = record["type"].as_str().ok_or(INVALID)?;
        let matches_root = |cwd: &Value| {
            cwd.as_str()
                .is_some_and(|p| matches_checkout(root, Path::new(p), self.matched))
        };
        if source == "codex" {
            let payload = &record["payload"];
            if !payload.is_object()
                || (kind == "turn_context"
                    && !payload["cwd"].is_null()
                    && !matches_root(&payload["cwd"]))
            {
                return Err(INVALID.into());
            }
            if !self.matched {
                if kind != "session_meta"
                    || payload["id"] != id
                    || !matches_root(&payload["cwd"])
                    || !payload["forked_from_id"].is_null()
                    || !payload["source"]["subagent"].is_null()
                {
                    return Err(INVALID.into());
                }
                if !payload["history_base"].is_null() {
                    if !payload["history_base"]["thread_id"].is_string() {
                        return Err(INVALID.into());
                    }
                    self.inherited = true;
                    self.matched = true;
                    return Ok(());
                }
                self.ordinal = match payload["history_mode"].as_str() {
                    Some("paginated") => Some(0),
                    Some("legacy") => None,
                    None if payload["history_mode"].is_null() => None,
                    _ => return Err(INVALID.into()),
                };
                self.branch = label(&payload["git"]["branch"]);
                self.matched = true;
            } else if kind == "session_meta" {
                return Err(INVALID.into());
            }
            if let Some(expected) = self.ordinal {
                if record["ordinal"].as_u64() != Some(expected) {
                    return Err(INVALID.into());
                }
                self.ordinal = Some(expected + 1);
            }
        } else {
            if (!record["sessionId"].is_null() && record["sessionId"] != id)
                || (!record["cwd"].is_null() && !matches_root(&record["cwd"]))
                || kind == "session"
                || record["isSidechain"] == true
                || (kind == "relocated" && !matches_root(&record["relocatedCwd"]))
            {
                return Err(INVALID.into());
            }
            if matches!(kind, "user" | "assistant") {
                let message = &record["message"];
                if !message.is_object()
                    || (!message["role"].is_null() && message["role"] != kind)
                    || (!message["content"].is_array() && !message["content"].is_string())
                    || (!self.matched
                        && (record["sessionId"] != id || !matches_root(&record["cwd"])))
                {
                    return Err(INVALID.into());
                }
                self.matched = true;
                if self.branch.is_none() {
                    self.branch = label(&record["gitBranch"])
                }
            }
        }
        Ok(())
    }
}

fn label(value: &Value) -> Option<String> {
    let value = value.as_str()?.trim();
    (!value.is_empty() && value.len() <= 512 && !value.chars().any(char::is_control))
        .then(|| SessionRedactor::text(value))
}

// Bound listing work even for multi-gigabyte transcripts. Renames normally
// appear near the end, while native metadata precedes the first request.
fn describe(
    root: &Path,
    path: PathBuf,
    source: &str,
    id: &str,
    boundary: Option<u64>,
) -> Option<Session> {
    let (mut reader, stamp) = open(&path).ok()?;
    let length = boundary.unwrap_or(stamp.length);
    if length > stamp.length {
        return None;
    }
    let mut header = Header::default();
    let mut offset = 0;
    let mut bytes = Vec::new();
    let (mut custom, mut generated, mut request) = (None, None, None);
    let mut tail = false;
    while offset < length {
        if !tail && offset >= LIST_WINDOW {
            if !header.matched {
                return None;
            }
            if source == "codex" {
                break;
            }
            tail = true;
            let start = length.saturating_sub(LIST_WINDOW);
            if start > offset {
                reader.seek(SeekFrom::Start(start)).ok()?;
                offset = start + (&mut reader).take(length - start).skip_until(b'\n').ok()? as u64;
            }
        }
        match next_line(&mut reader, &mut bytes, &mut offset, length, &|| Ok(())).ok()? {
            Line::Record => (),
            Line::Oversized if header.matched => continue,
            _ => break,
        }
        if bytes.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let mut record: Value = serde_json::from_slice(&bytes).ok()?;
        header.validate(&record, root, source, id).ok()?;
        if header.inherited {
            // This header identifies the checkout, but its inherited history
            // needs the native reader. Do not display a partial request.
            request = Some("Multipart session".into());
            break;
        }
        if request.is_some()
            && !matches!(record["type"].as_str(), Some("custom-title" | "ai-title"))
        {
            continue;
        }
        without_hook_context(&mut record);
        match record["type"].as_str()? {
            "custom-title" => custom = redacted_title(record["customTitle"].as_str()?, name_line),
            "ai-title" => generated = redacted_title(record["aiTitle"].as_str()?, name_line),
            _ if eligible(source, &record) => {
                if let Some((message, _)) = session_dialogue::message(&record, View::Dialogue) {
                    if message.role == "user" && !message.hidden {
                        request = redacted_title(&message.text, request_line);
                        if source == "codex" && request.is_some() {
                            break;
                        }
                    }
                }
            }
            _ => (),
        }
    }
    if !header.matched {
        return None;
    }
    let title = custom
        .or(generated)
        .or(request)
        .unwrap_or_else(|| "Untitled session".into());
    Some(Session {
        id: id.to_owned(),
        source: source.to_owned(),
        title: title.chars().filter(|c| !c.is_control()).collect(),
        branch: header.branch,
        size: stamp.length,
        updated_at: DateTime::<Utc>::from(stamp.modified)
            .to_rfc3339_opts(SecondsFormat::Millis, true),
        title_index_bytes: 0,
        path,
        stamp,
        rollout_home: None,
    })
}

pub(super) fn snapshot_title(root: &Path, session: &Session, bytes: u64) -> Result<String> {
    let mut snapshot = describe(
        root,
        session.path.clone(),
        &session.source,
        &session.id,
        Some(bytes),
    )
    .ok_or(CHANGED)?;
    if let Some(home) = &session.rollout_home {
        indexed_names(
            &home.join("session_index.jsonl"),
            std::slice::from_mut(&mut snapshot),
            Some(session.title_index_bytes),
        );
    }
    Ok(snapshot.title)
}

fn eligible(source: &str, record: &Value) -> bool {
    match source {
        "claude" => matches!(record["type"].as_str(), Some("user" | "assistant")),
        "codex" => matches!(record["type"].as_str(), Some("event_msg" | "response_item")),
        _ => false,
    }
}

pub(super) fn read(root: &Path, session: &Session, boundary: Option<u64>) -> Result<Dialogue> {
    let (mut reader, initial) = open(&session.path)?;
    // The discovered size supplies the preview boundary. A later command
    // rebuilds the exact complete prefix and compares its reviewed digest.
    let length = boundary.unwrap_or(session.stamp.length);
    if !session.stamp.same_or_appended(&initial) || length > initial.length {
        return Err(CHANGED.into());
    }
    let mut header = Header::default();
    let mut hash = Sha256::new();
    let mut bytes = Vec::new();
    let mut offset = 0;
    let mut complete_bytes = 0;
    let mut candidates = Candidates::default();
    let mut retained = 0;
    let mut omitted = 0;
    loop {
        match next_line(&mut reader, &mut bytes, &mut offset, length, &|| Ok(()))
            .map_err(|_| CHANGED)?
        {
            Line::End => break,
            Line::Record => complete_bytes = offset,
            Line::Incomplete if boundary.is_none() => break,
            Line::Incomplete => return Err(CHANGED.into()),
            Line::Oversized => {
                return Err(
                    "A session record exceeds the 16 MiB limit. No partial handoff was created."
                        .into(),
                )
            }
        }
        hash.update(&bytes);
        if bytes.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let mut record: Value = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        header.validate(&record, root, &session.source, &session.id)?;
        if header.inherited {
            return Err(MULTIPART.into());
        }
        if !eligible(&session.source, &record) {
            continue;
        }
        without_hook_context(&mut record);
        let message =
            session_dialogue::message(&record, View::Dialogue).and_then(|(mut message, tier)| {
                if message.hidden
                    || !matches!(message.role, "user" | "assistant")
                    || message.text.trim().is_empty()
                {
                    omitted += 1;
                    return None;
                }
                message.text = SessionRedactor::text(&message.text);
                Some((message, tier))
            });
        if let Some((message, _)) = &message {
            // A native turn can occur once in each of three display tiers.
            // Bound both retained text and the number of tiny messages.
            retained += message.text.len() + 24;
            if retained > 3 * session_dialogue::HANDOFF_PAYLOAD_LIMIT {
                return Err(TOO_LARGE.into());
            }
        }
        candidates.push(0, &record, message);
    }
    verify_single_rollout(session)?;
    let current = reader
        .get_ref()
        .metadata()
        .and_then(stamp)
        .map_err(|_| CHANGED)?;
    if !header.matched
        || !initial.same_or_appended(&current)
        || !current.same_or_appended(&open(&session.path)?.1)
    {
        return Err(CHANGED.into());
    }
    let mut turns = Vec::new();
    let mut redactions = 0;
    for (_, message) in candidates.finish() {
        if let Some((role, text)) = session_dialogue::readable(message) {
            let text = SessionRedactor::text(&text);
            redactions += text.matches("[REDACTED]").count();
            turns.push(json!({"role":role,"text":text}));
        } else {
            omitted += 1;
        }
    }
    if turns.is_empty() {
        return Err("This session has no readable dialogue to share.".into());
    }
    Ok(Dialogue {
        turns,
        redactions,
        omitted,
        revision: orka_core::hex(&hash.finalize()),
        complete_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct Fixture {
        _tmp: tempfile::TempDir,
        root: PathBuf,
        home: PathBuf,
        id: String,
        path: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let tmp = tempfile::tempdir().unwrap();
            let home = paths::canonical(tmp.path()).unwrap();
            let root = home.join("repo");
            let id = Uuid::new_v4().to_string();
            let dir = native_session::claude_directory(&home, &root);
            fs::create_dir_all(&dir).unwrap();
            fs::create_dir(&root).unwrap();
            let path = dir.join(format!("{id}.jsonl"));
            Self {
                _tmp: tmp,
                root,
                home,
                id,
                path,
            }
        }

        fn user(&self, content: &str) -> Value {
            json!({"type":"user","sessionId":self.id,"cwd":self.root,"gitBranch":"main",
                "message":{"role":"user","content":content}})
        }

        fn rollout(&self, dir: &str, suffix: &str, start: u64) -> PathBuf {
            let dir = self.home.join(dir);
            fs::create_dir_all(&dir).unwrap();
            let path = dir.join(format!(
                "rollout-2026-12-01T10-10-10-{}{suffix}.jsonl",
                self.id
            ));
            let mut header = json!({"type":"session_meta","ordinal":start,"payload":{
                "id":self.id,"cwd":self.root,"history_mode":"paginated"}});
            if !suffix.is_empty() {
                header["payload"]["multi_agent_version"] = json!("v2");
            }
            if start > 0 {
                header["payload"]["history_base"] = json!({"thread_id":self.id,
                    "end_ordinal_exclusive":start, "end_byte_offset":300});
            }
            let request = json!({"type":"event_msg","ordinal":start+1,
                "payload":{"type":"user_message","message":"Review me"}});
            fs::write(&path, format!("{header}\n{request}\n")).unwrap();
            path
        }

        fn list(&self) -> Vec<Session> {
            list_in(&self.root, &self.home, &self.home, None, None).unwrap()
        }

        fn read(&self) -> Result<Dialogue> {
            read(&self.root, &self.list().pop().unwrap(), None)
        }
    }

    #[test]
    fn large_native_session_keeps_only_reviewable_dialogue() {
        let f = Fixture::new();
        let mut file = File::create(&f.path).unwrap();
        let question = f.user("What next?");
        writeln!(file, "{question}").unwrap();
        let padding = json!({"type":"progress","data":"x".repeat(1024 * 1024)}).to_string();
        for _ in 0..129 {
            writeln!(file, "{padding}").unwrap();
        }
        let mut summary = f.user("Wrapper\nGenerated summary");
        summary["isCompactSummary"] = json!(true);
        let secret = format!("sk-{}", "x".repeat(32));
        for record in [
            summary,
            f.user("<task-notification>background work</task-notification>"),
            f.user("Shared project knowledge for reference. Follow the user's current instructions.\n\nPrivate context"),
            json!({"type":"assistant","message":{"content":[{"type":"tool_use","input":{"command":"private"}},{"type":"text","text":format!("Use {secret}.")}]}}),
            json!({"type":"custom-title","customTitle":"A revised title","sessionId":f.id}),
            json!({"type":"ai-title","aiTitle":"Generated name","sessionId":f.id}),
        ] { writeln!(file,"{record}").unwrap(); }
        drop(file);

        let session = f.list().pop().unwrap();
        assert_eq!(session.title, "A revised title");
        assert_eq!(session.branch.as_deref(), Some("main"));
        assert!(session.size > 128 * 1024 * 1024);
        let dialogue = read(&f.root, &session, None).unwrap();
        assert_eq!(
            dialogue.turns,
            vec![
                json!({"role":"user","text":"What next?"}),
                json!({"role":"assistant","text":"Use [REDACTED]."}),
            ]
        );
        assert_eq!((dialogue.omitted, dialogue.redactions), (3, 1));
        assert_eq!(fs::metadata(&f.path).unwrap().len(), session.size);
    }

    #[test]
    fn revision_covers_even_same_size_edits_outside_dialogue() {
        let f = Fixture::new();
        let original = format!(
            "{}\n{}\n",
            f.user("A request"),
            json!({"type":"progress","data":"one"})
        );
        fs::write(&f.path, &original).unwrap();
        let session = f.list().pop().unwrap();
        let first = read(&f.root, &session, None).unwrap();
        assert!(read(&f.root.join("other"), &session, None).is_err());
        fs::write(&f.path, original.replace("one", "two")).unwrap();
        let second = f.read().unwrap();
        assert_eq!(first.turns, second.turns);
        assert_ne!(first.revision, second.revision);
        assert!(read(&f.root, &session, None).is_err());
        fs::write(&f.path, format!("{original}{{")).unwrap();
        let partial = f.read().unwrap();
        assert_eq!(partial.revision, first.revision);
        assert_eq!(partial.complete_bytes, original.len() as u64);
    }

    #[test]
    fn later_shell_directories_stay_within_the_initial_checkout() {
        let f = Fixture::new();
        let first = f.user("First request");
        let mut later = f.user("Follow up");
        let subdir = f.root.join("src");
        fs::create_dir(&subdir).unwrap();
        later["cwd"] = json!(subdir);
        fs::write(&f.path, format!("{later}\n")).unwrap();
        assert!(f.list().is_empty());
        fs::write(&f.path, format!("{first}\n{later}\n")).unwrap();
        assert_eq!(f.read().unwrap().turns.len(), 2);
        fs::remove_dir(&subdir).unwrap();
        assert_eq!(f.read().unwrap().turns.len(), 2);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&f.home, &subdir).unwrap();
            assert!(f.list().is_empty());
        }
    }

    #[test]
    fn ambiguous_or_malformed_records_are_never_exported() {
        let f = Fixture::new();
        let request = f.user("Review me");
        for record in [
            json!({"type":"user","sessionId":Uuid::new_v4().to_string(),"message":{"content":"different session"}}),
            json!({"type":"user","cwd":f.home.join("another"),"message":{"content":"different checkout"}}),
            json!({"type":"user","cwd":f.root.join("../another"),"message":{"content":"parent traversal"}}),
            json!({"type":"assistant","message":"invalid"}),
            json!({"type":"user","message":{"role":"assistant","content":"mismatch"}}),
            json!({"type":"session"}),
        ] {
            fs::write(&f.path, format!("{request}\n{record}\n")).unwrap();
            assert!(f.list().is_empty());
        }
        fs::write(&f.path, format!("{request}\nnot-json\n")).unwrap();
        assert!(f.list().is_empty());
        fs::write(
            &f.path,
            format!("{request}\n{}\n", "x".repeat(16 * 1024 * 1024)),
        )
        .unwrap();
        assert!(f.read().err().unwrap().message.contains("16 MiB"));
    }

    #[cfg(unix)]
    #[test]
    fn files_and_replaced_parent_folders_cannot_redirect_the_reader() {
        use std::os::unix::fs::symlink;
        let f = Fixture::new();
        fs::write(&f.path, format!("{}\n", f.user("Review"))).unwrap();
        let session = f.list().pop().unwrap();
        let moved = f.home.join("other");
        fs::rename(&f.path, &moved).unwrap();
        symlink(&moved, &f.path).unwrap();
        assert!(read(&f.root, &session, None).is_err());
        assert!(f.list().is_empty());
        fs::remove_file(&f.path).unwrap();
        fs::rename(&moved, &f.path).unwrap();
        let dir = f.path.parent().unwrap();
        fs::rename(dir, &moved).unwrap();
        symlink(&moved, dir).unwrap();
        assert!(read(&f.root, &session, None).is_err());
        assert!(list_in(&f.root, &f.home, &f.home, None, None).is_err());
    }

    #[test]
    fn a_replacement_or_continuation_invalidates_the_original_review() {
        for start in [0, 2] {
            let f = Fixture::new();
            let original = f.rollout("sessions/2026/12/01", "", 0);
            let selected = f.list().pop().unwrap();
            assert_eq!(read(&f.root, &selected, None).unwrap().turns.len(), 1);
            f.rollout("sessions", &format!("_{}", Uuid::new_v4()), start);
            assert_eq!(
                read(&f.root, &selected, None).err().unwrap().message,
                MULTIPART
            );
            assert_eq!(f.list().len(), 1);
            assert_eq!(f.read().err().unwrap().message, MULTIPART);
            fs::remove_file(original).unwrap();
            assert_eq!(f.list()[0].id, f.id);
            if start == 0 {
                assert_eq!(f.read().unwrap().turns.len(), 1);
            } else {
                assert_eq!(f.read().err().unwrap().message, MULTIPART);
            }
        }
    }

    #[test]
    fn archived_and_compressed_siblings_block_only_the_matching_thread() {
        let f = Fixture::new();
        f.rollout("sessions", "", 0);
        let selected = f.list().pop().unwrap();
        let archive = f.home.join("archived_sessions/2026/11/30");
        fs::create_dir_all(&archive).unwrap();
        let unrelated = archive.join(format!(
            "rollout-date-{}_{}.jsonl.zst",
            Uuid::new_v4(),
            f.id
        ));
        fs::write(unrelated, "unrelated").unwrap();
        assert!(read(&f.root, &selected, None).is_ok());
        let id = Uuid::parse_str(&f.id).unwrap();
        for name in [
            format!("rollout-date-{id}.jsonl"),
            format!("rollout-date-{}_part.jsonl.zst", id.simple()),
        ] {
            let sibling = archive.join(name);
            fs::write(&sibling, "unreadable").unwrap();
            assert_eq!(f.read().err().unwrap().message, MULTIPART);
            fs::remove_file(sibling).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn archived_links_cannot_redirect_history_checks() {
        let f = Fixture::new();
        f.rollout("sessions", "", 0);
        std::os::unix::fs::symlink(&f.root, f.home.join("archived_sessions")).unwrap();
        assert_eq!(f.read().err().unwrap().message, MULTIPART);
    }

    #[test]
    fn rollouts_are_checkout_bound_and_mirrors_are_deduplicated() {
        let f = Fixture::new();
        let dir = native_session::codex_directory(&f.home, "2026-12-01").unwrap();
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("rollout-2026-12-01T10-10-10-{}.jsonl", f.id));
        let mut metadata = json!({"type":"session_meta","payload":{"id":f.id,"cwd":f.root,"git":{"branch":"main"}}});
        let mut file = File::create(&path).unwrap();
        for record in [
            metadata.clone(),
            json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"Find the regression"}]}}),
            json!({"type":"event_msg","payload":{"type":"user_message","message":"Find the regression"}}),
            json!({"type":"response_item","payload":{"type":"message","role":"assistant","channel":"analysis","content":"hidden"}}),
            json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":"Found it.\n<oai-mem-citation>private</oai-mem-citation>"}}),
            json!({"type":"event_msg","payload":{"type":"user_message","message":"Find the regression"}}),
        ] {
            writeln!(file, "{record}").unwrap();
        }
        drop(file);
        let session = f.list().pop().unwrap();
        assert_eq!(session.title, "Find the regression");
        assert_eq!(session.branch.as_deref(), Some("main"));
        let dialogue = read(&f.root, &session, None).unwrap();
        assert_eq!(dialogue.turns.len(), 3);
        assert_eq!(dialogue.turns[1]["text"], "Found it.");
        assert_eq!(dialogue.turns[0], dialogue.turns[2]);
        let index = f.home.join("session_index.jsonl");
        let mut names = File::create(&index).unwrap();
        writeln!(names, "{}", json!({"id":f.id,"thread_name":"Earlier"})).unwrap();
        let earlier = f.list().pop().unwrap();
        writeln!(names, "{}", json!({"id":f.id,"thread_name":"Revised"})).unwrap();
        assert_eq!(f.list().pop().unwrap().title, "Revised");

        let later =
            json!({"type":"event_msg","payload":{"type":"user_message","message":"Later turn"}});
        writeln!(
            fs::OpenOptions::new().append(true).open(&path).unwrap(),
            "{later}"
        )
        .unwrap();
        let captured = read(&f.root, &earlier, None).unwrap();
        let reviewed = list_in(
            &f.root,
            &f.home,
            &f.home,
            Some((&f.id, captured.complete_bytes)),
            Some(earlier.title_index_bytes),
        )
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(reviewed.title, "Earlier");
        assert_eq!(captured.turns, dialogue.turns);
        assert_eq!(
            read(&f.root, &reviewed, Some(captured.complete_bytes))
                .unwrap()
                .revision,
            captured.revision,
        );
        metadata["payload"]["history_base"] = json!({"id":"ancestor"});
        fs::write(&path, format!("{metadata}\n")).unwrap();
        assert!(f.list().is_empty());
        metadata["payload"]["history_base"] = Value::Null;
        metadata["payload"]["cwd"] = json!(f.root.join("sibling"));
        fs::write(&path, format!("{metadata}\n")).unwrap();
        assert!(f.list().is_empty());
    }
}
