use super::{clone_url, source, Context};
use crate::{
    db::{self, Result},
    onboarding::discovery::{
        github_checkout_identity, github_clone_name, github_remote_name, github_source_remotes,
        key_for_remote, remote_keys,
    },
    projects, sources, sync,
};
use serde_json::{json, Value};
use std::{path::Path, time::Duration};
use tokio::time::{timeout_at, Instant};

const MAX_REMOTE_CHECKS: usize = 8;
const MATCH_UNAVAILABLE: &str =
    "Couldn’t check whether this repository is already in this project. Retry or choose an existing source.";

const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const AMBIGUOUS: &str =
    "Several sources match this repository. Choose the intended source in Source folders.";

// Keep the full timeout for a slow lookup. Share the two attempts' time budget
// across all remotes in a folder.
// Only identity checks go through here. Never replay a repair or a connection.
async fn check_repository(
    context: &Context,
    action: &str,
    input: Value,
    deadline: Instant,
) -> Result<Value> {
    for _ in 0..2 {
        let limit = deadline.min(Instant::now() + CHECK_TIMEOUT);
        if Instant::now() >= limit {
            break;
        }
        match timeout_at(limit, context.api(action, input.clone())).await {
            Ok(Ok(reply)) if reply["state"] == "unavailable" && reply["reason"] == "retry" => {}
            Ok(Err(error)) if sync::temporary_service_failure(&error) => {}
            Ok(result) => return result,
            Err(_) => {}
        }
        context.check()?;
    }
    Ok(json!({"state":"unavailable","reason":"retry"}))
}

pub(crate) fn verification_error(reply: &Value) -> &'static str {
    match reply["reason"].as_str() {
        Some("github-access") => "Check GitHub access to this repository, then retry.",
        Some("github-sign-in") => "Connect GitHub in Source folders, then retry.",
        _ => "Couldn’t verify this checkout yet. Retry, or choose another folder.",
    }
}

pub(crate) async fn matching_source(
    (user, service): (&str, &str),
    project: &str,
    root: &Path,
    allow_unavailable: bool,
) -> Result<Option<String>> {
    let context = Context {
        user: user.into(),
        service: service.into(),
    };
    let deadline = Instant::now() + 2 * CHECK_TIMEOUT;
    let names = github_source_remotes(root)?;
    if names.len() > MAX_REMOTE_CHECKS {
        return Err(MATCH_UNAVAILABLE.into());
    }
    let mut matched = None;
    let mut unavailable = None;
    for remote in names {
        let input = json!({"projectId":project,"remote":remote});
        let reply = check_repository(&context, "match-source", input, deadline)
            .await
            .map_err(|_| MATCH_UNAVAILABLE)?;
        match reply["state"].as_str() {
            Some("matched") => {
                let id = reply["sourceId"].as_str().ok_or(MATCH_UNAVAILABLE)?;
                if matched.as_deref().is_some_and(|previous| previous != id) {
                    return Err(AMBIGUOUS.into());
                }
                matched = Some(id.to_owned());
            }
            Some("no-match") => {}
            Some("unavailable") => {
                let hint = match reply["reason"].as_str() {
                    Some("github-access") => "Check your GitHub repository access.",
                    Some("github-sign-in") => "Check your GitHub connection.",
                    Some("retry") => "",
                    _ => return Err(MATCH_UNAVAILABLE.into()),
                };
                unavailable.get_or_insert(hint);
            }
            _ => return Err(MATCH_UNAVAILABLE.into()),
        }
    }
    if matched.is_some() || allow_unavailable {
        return Ok(matched);
    }
    match unavailable {
        Some("") => Err(MATCH_UNAVAILABLE.into()),
        Some(hint) => Err(format!("{MATCH_UNAVAILABLE} {hint}")),
        None => Ok(None),
    }
}

pub(super) fn review_folders(db: &rusqlite::Connection, input: Value) -> Result<Value> {
    let project_id = input["projectId"].as_str().ok_or("Missing project")?;
    let paths = input["paths"]
        .as_array()
        .filter(|paths| !paths.is_empty() && paths.len() <= 100)
        .ok_or("Choose between 1 and 100 source folders")?;
    let project = crate::governance::project(db, project_id)?;
    let sources = project["sources"]
        .as_array()
        .ok_or("Project sources are unavailable")?;
    let projects = db::rows(db, "SELECT value FROM projects", &[])?;
    let linked = sources
        .iter()
        .any(|source| sources::is_active_source(source) && source["repository"]["id"].is_string());
    paths.iter().map(|path| {
        let path = path.as_str().ok_or("Choose a folder")?;
        let root = match sources::selectable_root(path) {
            Ok(root) => root,
            Err(error) => return Ok(json!({"path":path,"state":"verify","message":error})),
        };
        if let Some(message) = sources::checkout_location_conflict(&projects, project_id, None, &root) {
            return Ok(json!({"path":path,"state":"blocked","message":message}));
        }
        let remotes = remote_keys(&root);
        match sources::checkout_source_index(sources, &root, &remotes) {
            Ok(candidate) if linked && remotes.as_ref().is_ok_and(|keys| !keys.is_empty())
                && !candidate.is_some_and(|index| sources::definite_local_match(&sources[index], &root, &remotes)) =>
                Ok(json!({"path":path,"state":"verify","message":"Checks for a matching repository when you connect."})),
            Ok(Some(index)) => {
                let source = &sources[index];
                Ok(json!({"path":path,"state":"matches","source":{"id":source["id"],"name":source["name"]}}))
            }
            Ok(None) if project["role"] == "owner" => Ok(json!({"path":path,"state":"new"})),
            Ok(None) => Ok(json!({"path":path,"state":"verify","message":"Ask a project owner to add this repository first."})),
            Err(error) => Ok(json!({"path":path,"state":"verify","message":error})),
        }
    }).collect::<Result<Vec<_>>>().map(Value::Array)
}

#[cfg(test)]
#[test]
fn folder_review_uses_the_same_location_rules_as_connect() {
    let fixture = tempfile::tempdir().unwrap();
    let db = db::open_at(&fixture.path().join("database")).unwrap();
    let parent = fixture.path().join("workspace");
    let connected = parent.join("team");
    let covered = connected.join("notes-app");
    let independent = parent.join("team-docs");
    let elsewhere = parent.join("elsewhere");
    for path in [&covered, &independent, &elsewhere] {
        std::fs::create_dir_all(path).unwrap();
    }
    let connected = connected.canonicalize().unwrap();
    let elsewhere = elsewhere.canonicalize().unwrap();
    db::upsert(
        &db,
        "projects",
        "one",
        "one",
        &json!({"id":"one","role":"owner","sources":[{"id":"team","name":"Team","path":connected}]}),
    )
    .unwrap();
    db::upsert(
        &db,
        "projects",
        "two",
        "two",
        &json!({"id":"two","role":"owner","sources":[{"id":"elsewhere","path":elsewhere}]}),
    )
    .unwrap();
    let paths = [&covered, &parent, &elsewhere, &connected, &independent];
    let rows = review_folders(&db, json!({"projectId":"one","paths":paths})).unwrap();
    for (index, path) in paths[..3].iter().enumerate() {
        let root = path.canonicalize().unwrap();
        let error = sources::check_checkout_location(&db, "one", None, &root).unwrap_err();
        assert_eq!(
            rows[index],
            json!({"path":path,"state":"blocked","message":error})
        );
    }
    assert_eq!(rows[3]["state"], "matches");
    assert_eq!(rows[3]["source"]["id"], "team");
    assert_eq!(rows[4]["state"], "new");
}

fn previous_remote(input: &Value) -> Result<Option<String>> {
    input
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            github_remote_name(value)
                .or_else(|| github_remote_name(&format!("https://github.com/{value}")))
                .ok_or_else(|| "Enter the former GitHub repository as owner/repository".into())
        })
        .transpose()
}

pub(crate) fn remote_key(name: &str) -> Option<String> {
    key_for_remote(&format!("https://github.com/{name}"))
}

fn reply_source(source: &mut Value, reply: &Value) -> Result<()> {
    let mut repository = reply["repository"].clone();
    let clone = repository["cloneUrl"]
        .as_str()
        .ok_or("Missing verified repository URL")?;
    clone_url(clone)?;
    let revision = reply["bindingRevision"]
        .as_u64()
        .filter(|revision| *revision > 0)
        .ok_or("Missing verified repository revision")?;
    if !repository["id"].is_string() {
        return Err("Missing verified repository identity".into());
    }
    repository["revision"] = json!(revision);
    source["repository"] = repository;
    source["repositoryRevision"] = json!(revision);
    if reply.get("remoteKey").is_some() {
        source["remoteKey"] = json!(reply["remoteKey"].as_str().filter(|key| !key.is_empty()));
    }
    Ok(())
}

pub(crate) async fn verify(
    context: (&str, &str),
    project: &str,
    source: &Value,
    root: &Path,
    previous: Option<&str>,
) -> Result<Value> {
    let context = Context {
        user: context.0.to_owned(),
        service: context.1.to_owned(),
    };
    let names = github_source_remotes(root)?;
    if names.is_empty() {
        return Ok(json!({"state":"different"}));
    }
    let folder = crate::indexer::folder_identity(root)?;
    let git = github_checkout_identity(root)?;
    let current = source["repository"]["cloneUrl"]
        .as_str()
        .and_then(github_remote_name);
    let mut names = names;
    if let Some(index) = names.iter().position(|name| Some(name) == current.as_ref()) {
        names.swap(0, index);
    }
    let mut fallback = json!({"state":"different","checkoutRemote":names.first()});
    let deadline = Instant::now() + 2 * CHECK_TIMEOUT;
    for name in names.into_iter().take(MAX_REMOTE_CHECKS) {
        let mut input = json!({"projectId":project,"sourceId":source["id"],"remote":name});
        if let Some(previous) = previous {
            input["previousRemote"] = json!(previous);
        }
        let mut reply = check_repository(&context, "verify-source", input, deadline).await?;
        reply["checkoutRemote"] = json!(name);
        match reply["state"].as_str() {
            Some("verified" | "repairable") => {
                if crate::indexer::folder_identity(root)? != folder
                    || github_checkout_identity(root)? != git
                    || !github_source_remotes(root)?.contains(&name)
                {
                    return Err("This checkout changed. Choose the folder again.".into());
                }
                return Ok(reply);
            }
            Some("unavailable") if reply["reason"] == "retry" => return Ok(reply),
            Some("unavailable") => fallback = reply,
            Some("needs-owner") if fallback["state"] != "unavailable" => fallback = reply,
            _ => {}
        }
    }
    Ok(fallback)
}

pub(crate) fn apply_verified(
    source: &mut Value,
    reply: &Value,
    keys: &[String],
    root: &Path,
    git_identity: &str,
) -> Result<()> {
    if source["repository"]["id"] != reply["repository"]["id"]
        || source["repositoryRevision"]
            .as_u64()
            .or_else(|| source["repository"]["revision"].as_u64())
            != reply["bindingRevision"].as_u64()
    {
        return Err("Repository link changed. Review this source before connecting.".into());
    }
    let checkout = reply["checkoutRemote"]
        .as_str()
        .and_then(remote_key)
        .filter(|key| keys.contains(key))
        .ok_or("This folder’s Git remote changed. Choose the folder again.")?;
    reply_source(source, reply)?;
    sources::remember_verified_checkout(source, root, &checkout, git_identity)
}

pub(crate) async fn remember_new_source(
    scope: (&str, &str),
    project_id: &str,
    source: &mut Value,
) -> Result<()> {
    let root = Path::new(source["path"].as_str().ok_or("Missing source folder")?).to_path_buf();
    let context = Context {
        user: scope.0.to_owned(),
        service: scope.1.to_owned(),
    };
    let pin = source["remoteKey"]
        .as_str()
        .ok_or("Missing saved repository")?;
    if !github_source_remotes(&root)?
        .iter()
        .any(|name| remote_key(name).as_deref() == Some(pin))
        || context.api("status", json!({})).await?["connected"] != true
    {
        return Ok(());
    }
    let git_identity = github_checkout_identity(&root)?;
    let reply = verify(scope, project_id, source, &root, None).await?;
    let Some(remote) = reply["checkoutRemote"]
        .as_str()
        .filter(|name| reply["state"] == "repairable" && remote_key(name).as_deref() == Some(pin))
    else {
        return Ok(());
    };
    let linked = context
        .api(
            "repair-source",
            json!({"projectId":project_id,"sourceId":source["id"],"remote":remote,
                "previousRemote":remote,"expectedRemoteKey":pin,
                "expectedRevision":reply["bindingRevision"],"expectedRepositoryId":reply["repository"]["id"]}),
        )
        .await?;
    if linked["state"] == "verified" && linked["repository"]["id"] == reply["repository"]["id"] {
        reply_source(source, &linked)?;
        let key = remote_key(remote).ok_or("Invalid GitHub repository")?;
        sources::remember_verified_checkout(source, &root, &key, &git_identity)?;
    }
    Ok(())
}

fn original_remote(source: &Value, root: &Path) -> Option<String> {
    let pin = source["remoteKey"].as_str()?;
    if source["repository"]["id"].is_string() || sources::matches_current_remote(source, root) {
        return None;
    }
    let pinned = |name: &String| remote_key(name).as_deref() == Some(pin);
    if let Some(name) = github_clone_name(root).filter(pinned) {
        return Some(name);
    }
    // A second checkout may still have the old remote configured.
    let old = Path::new(source["path"].as_str()?);
    if old == root || sources::source_folder_state(source) != "connected" {
        return None;
    }
    github_source_remotes(old).ok()?.into_iter().find(pinned)
}

pub(super) async fn folder_command(context: &Context, action: &str, input: Value) -> Result<Value> {
    let project_id = input["projectId"].as_str().ok_or("Missing project")?;
    let source_id = input["sourceId"].as_str().ok_or("Missing source")?;
    let root = sources::selectable_root(input["path"].as_str().ok_or("Choose a folder")?)?;
    let repairing = action == "repair-source-folder";
    context.check()?;
    let selected = source(context, project_id, source_id)?;
    let scope = (context.user.as_str(), context.service.as_str());
    let db = context.database()?;
    let mut lookup_alternate = false;
    let mut local_alternate = None;
    let previous = if !repairing {
        let project = crate::governance::project(&db, project_id)?;
        if let Some(connected) = sources::connected_checkout_source(&project, &selected, &root) {
            let connected_path = connected["path"]
                .as_str()
                .map(Path::new)
                .ok_or("Missing connected folder")?;
            return Ok(
                match sources::check_checkout_location(
                    &db,
                    project_id,
                    connected["id"].as_str(),
                    connected_path,
                ) {
                    Ok(()) => json!({"state":"verified","alreadyConnected":{
                        "id":connected["id"],"name":connected["name"],"path":connected["path"]
                    }}),
                    Err(message) => json!({"state":"different","message":message}),
                },
            );
        }
        let previous = previous_remote(&input["previousRemote"])?;
        if previous.is_none() {
            lookup_alternate = project["sources"].as_array().is_some_and(|sources| {
                sources.iter().any(|source| {
                    source["id"] != source_id
                        && sources::is_active_source(source)
                        && source["repository"]["id"].is_string()
                })
            });
            if let Some(alternate) = sources::alternate_checkout_source(&project, source_id, &root)
            {
                let suggestion = match sources::check_checkout_location(
                    &db,
                    project_id,
                    alternate["id"].as_str(),
                    &root,
                ) {
                    Ok(()) => json!({"state":"different","matchingSource":alternate}),
                    Err(message) => json!({"state":"different","message":message}),
                };
                if selected["repository"]["id"].is_null()
                    || !remote_keys(&root).is_ok_and(|keys| keys.len() > 1)
                {
                    return Ok(suggestion);
                }
                // A second remote can still verify the selected linked repository.
                local_alternate = Some(suggestion);
            }
        }
        if previous.is_none() && project["role"] == "owner" {
            original_remote(&selected, &root)
        } else {
            previous
        }
    } else {
        previous_remote(&input["previousRemote"])?
    };
    let location = sources::check_checkout_location(&db, project_id, Some(source_id), &root);
    drop(db);
    let mut reply = match location {
        Ok(()) => match verify(scope, project_id, &selected, &root, previous.as_deref()).await {
            // A legacy hint may identify a repository already linked to another source.
            Err(message)
                if lookup_alternate && previous.is_some() && message.starts_with("409:") =>
            {
                json!({"state":"different","message":message})
            }
            result => result?,
        },
        Err(message) if repairing => return Err(message),
        Err(message) => json!({"state":"different","message":message}),
    };
    if !repairing {
        if reply["state"] == "repairable" {
            reply["expectedRemoteKey"] = reply["remoteKey"].clone();
            reply["expectedRevision"] = reply["bindingRevision"].clone();
            reply["previousRemote"] = previous
                .as_deref()
                .map_or_else(|| reply["checkoutRemote"].clone(), |remote| json!(remote));
        } else if !matches!(reply["state"].as_str(), Some("verified" | "different"))
            && previous.is_none()
            && selected["repository"]["id"].is_null()
            && sources::matches_current_remote(&selected, &root)
        {
            reply = json!({"state":"verified"});
        }
        if lookup_alternate
            && matches!(
                reply["state"].as_str(),
                Some("different" | "needs-owner" | "unavailable")
            )
        {
            let alternate = match matching_source(scope, project_id, &root, false).await {
                Ok(matched) => matched,
                Err(message) if message == AMBIGUOUS => return Err(message),
                Err(_) => return Ok(reply),
            };
            if let Some(alternate) = alternate.filter(|id| id != source_id) {
                if local_alternate.is_some() {
                    return Err(AMBIGUOUS.into());
                }
                let db = context.database()?;
                if let Err(message) =
                    sources::check_checkout_location(&db, project_id, Some(&alternate), &root)
                {
                    return Ok(json!({"state":"different","message":message}));
                }
                if let Ok(matched) = source(context, project_id, &alternate) {
                    return Ok(
                        json!({"state":"different","matchingSource":{"id":matched["id"],"name":matched["name"]}}),
                    );
                }
            }
        }
        if reply["state"] == "different" {
            return Ok(local_alternate.unwrap_or(reply));
        }
        return Ok(reply);
    }
    let remote = reply["checkoutRemote"]
        .as_str()
        .ok_or("Could not verify this checkout. Check its GitHub remote and retry.")?;
    let expected_key = input["expectedRemoteKey"]
        .as_str()
        .ok_or("Review the repository repair before confirming it")?;
    let expected_revision = input["expectedRevision"]
        .as_u64()
        .ok_or("Review the repository repair before confirming it")?;
    let expected_repository = input["expectedRepositoryId"]
        .as_str()
        .ok_or("Review the repository repair before confirming it")?;
    if reply["repository"]["id"] != expected_repository {
        return Err("The GitHub repository changed. Review the connection and retry.".into());
    }
    let previous = match previous.as_deref() {
        Some(previous) => previous,
        None if remote_key(remote).as_deref() == Some(expected_key) => remote,
        _ => {
            return Err("Enter this source’s previous GitHub repository before repairing it".into())
        }
    };
    let repaired = context
        .api(
            "repair-source",
            json!({"projectId":project_id,"sourceId":source_id,"remote":remote,
                "previousRemote":previous,"expectedRemoteKey":expected_key,
                "expectedRevision":expected_revision,"expectedRepositoryId":expected_repository}),
        )
        .await?;
    if repaired["state"] != "verified" || repaired["repository"]["id"] != expected_repository {
        return Err(
            "Could not finish the repository repair. Review the connection and retry.".into(),
        );
    }
    let lock = projects::wait_for_lock_async(projects::FOREGROUND_LOCK_WAIT).await?;
    context.check()?;
    let mut project = crate::governance::project(&context.database()?, project_id)?;
    let cached = project["sources"]
        .as_array_mut()
        .and_then(|sources| sources.iter_mut().find(|source| source["id"] == source_id))
        .ok_or("Source no longer belongs to this project")?;
    reply_source(cached, &repaired)?;
    cached["verifiedRepositoryCheckout"] = Value::Null;
    db::upsert(
        &context.database()?,
        "projects",
        project_id,
        project_id,
        &project,
    )?;
    sources::connect_sources_locked(
        project_id.into(),
        vec![root.to_string_lossy().into_owned()],
        Some(source_id.into()),
        Some(scope),
        None,
        None,
        sources::FirstSync::AfterDelay,
        lock,
        sources::FolderOptions::default(),
    )
    .await?;
    Ok(json!({"state":"connected"}))
}
