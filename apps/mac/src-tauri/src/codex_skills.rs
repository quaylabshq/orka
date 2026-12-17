use crate::{
    db::{self, Result},
    native,
};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::path::Path;

pub(crate) fn refresh_key(project: &Value) -> Result<String> {
    let root = Path::new(project["path"].as_str().ok_or("Connect a folder")?);
    let project_id = project["id"].as_str().ok_or("Missing project")?;
    Ok(format!(
        "codex-skill-refresh:{project_id}:{}",
        db::digest(root.to_string_lossy().as_bytes())
    ))
}

pub fn queue(db: &Connection, project: &Value, changed: bool) -> Result<()> {
    let root = Path::new(project["path"].as_str().ok_or("Connect a folder")?);
    let project_id = project["id"].as_str().ok_or("Missing project")?;
    let key = refresh_key(project)?;
    if changed || db::get(db, &key)?.is_null() {
        db::set(
            db,
            &key,
            &json!({"projectId":project_id,"path":root,"pending":true,"requestId":uuid::Uuid::new_v4()}),
        )?;
    }
    Ok(())
}

#[cfg(test)]
pub fn refresh(db: &Connection) -> Result<()> {
    refresh_scoped(db, None)
}

fn refresh_scoped(db: &Connection, project: Option<&str>) -> Result<()> {
    let pending = db::rows(
        db,
        "SELECT json_set(value,'$.key',key) FROM meta WHERE key LIKE 'codex-skill-refresh:%'
         AND json_extract(value,'$.pending')=1
         AND (?1 IS NULL OR json_extract(value,'$.projectId')=?1)",
        &[&project],
    )?;
    if pending.is_empty() || native::binary("codex").is_err() || !native::codex_home()?.is_dir() {
        return Ok(());
    }
    let paths: Vec<_> = pending.iter().map(|item| item["path"].clone()).collect();
    native::Rpc::connect()?
        .call_optional("skills/list", json!({"cwds":paths,"forceReload":true}))?;
    for item in pending {
        complete(
            db,
            item["key"].as_str().ok_or("Missing refresh key")?,
            item["requestId"].as_str(),
        )?;
    }
    Ok(())
}

// The watcher refreshes outside the project lock. An older reply must
// not clear a newer request for the same checkout, even across a restart.
fn complete(db: &Connection, key: &str, request: Option<&str>) -> Result<()> {
    db.execute(
        "UPDATE meta SET value=json_set(value,'$.pending',json('false'))
         WHERE key=?1 AND json_extract(value,'$.requestId') IS ?2",
        rusqlite::params![key, request],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[test]
fn late_reader_reply_preserves_a_newer_refresh() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE meta(key TEXT PRIMARY KEY,value TEXT NOT NULL)")
        .unwrap();
    let source = json!({"id":"project","path":"/fixture"});
    let key = refresh_key(&source).unwrap();
    queue(&db, &source, true).unwrap();
    let first = db::get(&db, &key).unwrap();
    queue(&db, &source, true).unwrap();
    let second = db::get(&db, &key).unwrap();
    complete(&db, &key, first["requestId"].as_str()).unwrap();
    assert_eq!(db::get(&db, &key).unwrap(), second);
    complete(&db, &key, second["requestId"].as_str()).unwrap();
    assert_eq!(db::get(&db, &key).unwrap()["pending"], false);
}

pub fn retry(db: &Connection) -> Result<()> {
    retry_scoped(db, None)
}

pub(crate) fn retry_project(db: &Connection, project: &str) -> Result<()> {
    retry_scoped(db, Some(project))
}

fn retry_scoped(db: &Connection, project: Option<&str>) -> Result<()> {
    let projects = db::rows(db, "SELECT DISTINCT json_quote(json_extract(value,'$.projectId')) FROM meta WHERE key LIKE 'codex-skill-refresh:%' AND json_extract(value,'$.pending')=1", &[])?.into_iter().filter(|value|project.is_none_or(|id|value==id)).collect::<Vec<_>>();
    if projects.is_empty() {
        return Ok(());
    }
    let result = refresh_scoped(db, project)
        .map_err(|error| format!("Codex skill refresh pending: {error}"));
    // The watcher and a sync can finish in either order. Only a remaining
    // request can have a failure, and only the last success clears one.
    let tx = rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    for project in projects {
        let id = project.as_str().ok_or("Missing refresh project")?;
        let pending: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM meta WHERE key LIKE 'codex-skill-refresh:%'
             AND json_extract(value,'$.projectId')=?1 AND json_extract(value,'$.pending')=1)",
                [id],
                |row| row.get(0),
            )
            .map_err(|e| e.to_string())?;
        if pending == result.is_err() {
            crate::sync::record_result(&tx, &format!("{id}:codex-skills"), result.clone())?;
        }
    }
    tx.commit().map_err(|e| e.to_string())
}
