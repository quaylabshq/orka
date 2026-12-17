//! Keep the reviewed dialogue in memory until the user submits the handoff.
use super::{
    available_session, fit, native_session_id, redact_turns, review_error, HandoffSnapshot,
    Redactor, Request, Session, Turn, REVIEW_CHANGED,
};
use crate::{db, governance, sources, transcript};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{Duration, Instant},
};
use uuid::Uuid;

const LIMIT: usize = 8;
const LIFETIME: Duration = Duration::from_secs(30 * 60);
static REVIEWS: Mutex<VecDeque<Review>> = Mutex::new(VecDeque::new());

struct Dialogue {
    turns: Vec<Turn>,
    redactions: usize,
}

struct Review {
    token: Uuid,
    created: Instant,
    identity: Value,
    selection: Value,
    title: String,
    text: db::Result<Dialogue>,
    with_tools: Option<db::Result<Dialogue>>,
}

fn native_file_identity(db: &Connection, resource: &Value, id: &str) -> db::Result<Value> {
    if crate::agent_sessions::snapshot_source(&resource["source"]) && resource["source"] != "pi" {
        return Ok(Value::Null);
    }
    let binding = crate::indexer::binding(db, id)?;
    let paths = resource["paths"]
        .as_array()
        .or_else(|| binding["paths"].as_array());
    let identity = paths
        .and_then(|paths| paths.last())
        .and_then(Value::as_str)
        .and_then(|path| {
            let canonical = std::fs::canonicalize(path).ok()?;
            let stamp = crate::scan_cache::FileStamp::of(&canonical)?;
            Some(if stamp.inode == 0 {
                json!(canonical)
            } else {
                json!([stamp.device, stamp.inode])
            })
        });
    Ok(identity.unwrap_or(Value::Null))
}

fn identity(db: &Connection, resource: &Value, project: &Value, id: &str) -> db::Result<Value> {
    let source = sources::for_resource(project, resource).ok_or(REVIEW_CHANGED)?;
    sources::validate(&source).map_err(|_| REVIEW_CHANGED)?;
    Ok(json!([
        db.path(),
        db::get(db, "user")?,
        db::get(db, "config")?["apiUrl"],
        id,
        resource["projectId"],
        resource["sourceId"],
        resource["source"],
        resource["owner"],
        source["path"],
        source["folderIdentity"],
        native_session_id(db, id, resource)?,
        native_file_identity(db, resource, id)?,
    ]))
}

fn capture(mut turns: Vec<Turn>, source: &str, initial_redactions: usize) -> db::Result<Dialogue> {
    let mut redactor = Redactor {
        count: initial_redactions,
    };
    redact_turns(&mut turns, &mut redactor);
    fit(&mut json!({"source": source}), &mut turns)?;
    Ok(Dialogue {
        turns,
        redactions: redactor.count,
    })
}

pub(super) fn remember(
    db: &Connection,
    session: &Session,
    snapshot: &HandoffSnapshot,
    preview_turns: Vec<Turn>,
    redactions: usize,
) -> db::Result<Uuid> {
    let id = session.resource["resourceId"]
        .as_str()
        .ok_or(REVIEW_CHANGED)?;
    let identity = identity(db, &session.resource, &session.project, id)?;
    let token = Uuid::new_v4();
    let (text, with_tools) = if session.original_turns.is_some() {
        (capture(preview_turns, session.source, redactions), None)
    } else {
        (
            capture(session.turns(false)?, session.source, redactions),
            crate::agent_sessions::reads_tool_calls(session.source)
                .then(|| capture(preview_turns, session.source, redactions)),
        )
    };
    let entry = Review {
        token,
        created: Instant::now(),
        identity,
        selection: serde_json::to_value(&snapshot.selection).map_err(|_| REVIEW_CHANGED)?,
        title: snapshot.title.clone(),
        text,
        with_tools,
    };
    let mut reviews = REVIEWS.lock().map_err(|_| REVIEW_CHANGED)?;
    reviews.retain(|review| review.created.elapsed() < LIFETIME);
    if reviews.len() >= LIMIT {
        reviews.pop_front();
    }
    reviews.push_back(entry);
    Ok(token)
}

pub(super) type PreparedDialogue = (Value, Value, &'static str, bool, Vec<Turn>);

pub(super) fn resolve(
    db: &Connection,
    request: &Request,
    token: Uuid,
    redactor: &mut Redactor,
) -> db::Result<PreparedDialogue> {
    let id = &request.session;
    let resource = available_session(db, id).map_err(review_error)?;
    let inspected = transcript::inspection_source(db, id, None).map_err(review_error)?;
    if inspected.stored || resource["owner"] != db::get(db, "user")? {
        return Err(REVIEW_CHANGED.into());
    }
    let project = governance::project(db, resource["projectId"].as_str().ok_or(REVIEW_CHANGED)?)
        .map_err(review_error)?;
    let identity = identity(db, &resource, &project, id)?;
    let selection =
        serde_json::to_value(&request.snapshot.selection).map_err(|_| REVIEW_CHANGED)?;
    let source = super::session_source(&resource)?;
    let mut reviews = REVIEWS.lock().map_err(|_| REVIEW_CHANGED)?;
    reviews.retain(|review| review.created.elapsed() < LIFETIME);
    let review = reviews
        .iter()
        .find(|review| {
            review.token == token
                && review.identity == identity
                && review.selection == selection
                && review.title == request.snapshot.title
        })
        .ok_or(REVIEW_CHANGED)?;
    let (dialogue, include_tools) = match &review.with_tools {
        Some(dialogue) if request.include_tools => (dialogue, true),
        _ => (&review.text, false),
    };
    let dialogue = dialogue.as_ref().map_err(Clone::clone)?;
    redactor.count = dialogue.redactions;
    Ok((
        resource,
        project,
        source,
        include_tools,
        dialogue.turns.clone(),
    ))
}
