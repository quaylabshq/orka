//! Delivers the signed-in account's Only me memories to each machine it signs
//! in on, so a memory saved on one machine reaches prompts on the others.
//!
//! A complete listing of the account's items drives delivery, and each write
//! checks the account first. A memory joins its project's prompt context with
//! the Only me label and is never written to a file. Delivery stops while the
//! account keeps assistants and thencee from reading its Only me items, and
//! what the listing no longer holds leaves again. A memory the team holds
//! under the same ID is the team's.

use super::{check_account, ITEMS, SETTINGS};
use crate::{
    db::{self, Result},
    memory_context, projects, sync,
};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// A project's delivered memories, under `{MEMORIES}:{project}`.
const MEMORIES: &str = "only-me-memories";
/// The most memories, newest first, and the largest one a project receives.
const MEMORY_ITEMS: usize = 128;
const MEMORY_BYTES: usize = 64 * 1024;
/// How Hosted MCP labels an Only me block in project context.
pub(crate) const LABEL: &str = "Only me: visible only to you. Don't quote it into Team items.";

fn scope(owner: &str, origin: &str) -> Value {
    json!([owner, origin.trim_end_matches('/')])
}

/// The account and service `db` belongs to, as delivery records them.
fn signed_in(db: &Connection) -> Result<Value> {
    let (user, config) = (db::get(db, "user")?, db::get(db, "config")?);
    Ok(match (user.as_str(), config["apiUrl"].as_str()) {
        (Some(owner), Some(origin)) => scope(owner, origin),
        _ => Value::Null,
    })
}

/// Whether the service refused this sign-in its Only me items, as it does for
/// thencee while the account pauses their use.
pub(crate) fn refused(error: &str) -> bool {
    sync::SyncError(error).status() == Some(403)
}

/// The account's Only me memories delivered to a project, for its prompt
/// context. Each is labelled `onlyMe`.
pub(crate) fn memories(db: &Connection, project: &Value) -> Result<Vec<memory_context::Entry>> {
    let id = project["id"].as_str().ok_or("Missing project")?;
    let delivered = db::get(db, &format!("{MEMORIES}:{id}"))?;
    if delivered.is_null() || delivered["scope"] != signed_in(db)? {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for item in delivered["items"].as_array().into_iter().flatten() {
        let (Some(item_id), Some(text)) = (item["id"].as_str(), item["text"].as_str()) else {
            continue;
        };
        if team_holds(db, id, item_id)? {
            continue;
        }
        entries.push(memory_context::Entry {
            resource: json!({
                "resourceId":item_id,"kind":"memory","title":item["title"],
                "revision":item["revision"],"onlyMe":true,
                "files":[{"hash":db::digest(text.as_bytes())}],
            }),
            text: text.to_owned(),
            fingerprint: String::new(),
        });
    }
    Ok(entries)
}

fn team_holds(db: &Connection, project: &str, id: &str) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM resources WHERE project=?1 AND id=?2
            AND coalesce(json_extract(value,'$.deleted'),0)=0)",
        rusqlite::params![project, id],
        |row| row.get(0),
    )
    .map_err(|error| error.to_string())
}

/// Brings this machine in line with a complete listing of the account's Only
/// me items. A sign-in the service refuses them gets none.
pub(crate) async fn deliver(owner: &str, origin: &str, items: &[Value]) -> Result<()> {
    match deliver_listed(owner, origin, items).await {
        Err(error) if refused(&error) => withdraw(owner, origin),
        result => result,
    }
}

async fn deliver_listed(owner: &str, origin: &str, items: &[Value]) -> Result<()> {
    let projects = projects_here(&check_account(owner, origin)?)?;
    let listed: Vec<&Value> = items
        .iter()
        .filter(|item| {
            item["kind"] == "memory"
                && item["projectId"]
                    .as_str()
                    .is_some_and(|id| projects.contains_key(id))
        })
        .collect();
    if listed.is_empty() {
        return withdraw(owner, origin);
    }
    // Assistants and thencee use Only me items only while the account allows it.
    let settings = sync::api_at(owner, origin, "GET", SETTINGS, None).await?;
    if settings["allowMcpRead"] != true {
        return withdraw(owner, origin);
    }
    let scope = scope(owner, origin);
    let mut delivered = BTreeMap::new();
    for project in projects.keys() {
        let previous = db::get(
            &check_account(owner, origin)?,
            &format!("{MEMORIES}:{project}"),
        )?;
        let known: BTreeMap<&str, &Value> = if previous["scope"] == scope {
            previous["items"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|item| Some((item["id"].as_str()?, item)))
                .collect()
        } else {
            BTreeMap::new()
        };
        let mut items = Vec::new();
        // The listing is newest first.
        for item in listed
            .iter()
            .filter(|item| item["projectId"] == project.as_str())
            .take(MEMORY_ITEMS)
        {
            let Some(id) = item["id"].as_str() else {
                continue;
            };
            match known.get(id) {
                Some(known) if known["revision"] == item["revision"] => {
                    items.push((*known).clone());
                }
                _ => items.extend(read_memory(owner, origin, project, id).await?),
            }
        }
        if !items.is_empty() {
            delivered.insert(project.clone(), items);
        }
    }
    let db = check_account(owner, origin)?;
    let tx = db
        .unchecked_transaction()
        .map_err(|error| error.to_string())?;
    clear_memories(&tx)?;
    for (project, items) in delivered {
        db::set(
            &tx,
            &format!("{MEMORIES}:{project}"),
            &json!({"scope":scope,"items":items}),
        )?;
    }
    tx.commit().map_err(|error| error.to_string())
}

/// The active projects delivery reaches. A thencee engine reaches its own.
fn projects_here(db: &Connection) -> Result<BTreeMap<String, Value>> {
    let own = crate::host::get().standalone_project();
    Ok(db::rows(
        db,
        &format!("SELECT value FROM projects WHERE {}", projects::ACTIVE),
        &[],
    )?
    .into_iter()
    .filter_map(|project| Some((project["id"].as_str()?.to_owned(), project)))
    .filter(|(id, _)| own.is_none_or(|own| own == id))
    .collect())
}

/// A listed memory in full, or `None` when the service no longer has it or
/// it is too large to deliver.
async fn read_memory(owner: &str, origin: &str, project: &str, id: &str) -> Result<Option<Value>> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Ok(None);
    }
    let item = match sync::api_at(owner, origin, "GET", &format!("{ITEMS}/{id}"), None).await {
        Ok(item) => item,
        Err(error) if sync::SyncError(&error).status() == Some(404) => return Ok(None),
        Err(error) => return Err(error),
    };
    Ok(item["content"]["text"]
        .as_str()
        .filter(|text| {
            item["id"] == id
                && item["kind"] == "memory"
                && item["projectId"] == project
                && text.len() <= MEMORY_BYTES
        })
        .map(|text| json!({"id":id,"title":item["title"],"revision":item["revision"],"text":text})))
}

pub(super) fn clear_memories(db: &Connection) -> Result<()> {
    db.execute(
        "DELETE FROM meta WHERE key LIKE ?1",
        [format!("{MEMORIES}:%")],
    )
    .map(drop)
    .map_err(|error| error.to_string())
}

/// Takes everything delivered to this account and service off this machine.
pub(crate) fn withdraw(owner: &str, origin: &str) -> Result<()> {
    clear_memories(&check_account(owner, origin)?)
}
