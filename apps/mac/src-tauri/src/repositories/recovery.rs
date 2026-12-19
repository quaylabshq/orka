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
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::time::{timeout_at, Instant};

const MAX_REMOTE_CHECKS: usize = 8;
pub(crate) const MATCH_UNAVAILABLE: &str =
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

const SIGN_IN: &str = "Connect GitHub in Source folders, then retry.";
const ACCESS: &str = "Check GitHub access to this repository, then retry.";
const RETRY: &str = "Couldn’t verify this checkout yet. Retry, or choose another folder.";

pub(crate) fn verification_error(reply: &Value) -> &'static str {
    match reply["reason"].as_str() {
        Some("github-access") => ACCESS,
        Some("github-sign-in") => SIGN_IN,
        _ => RETRY,
    }
}

pub(crate) async fn matching_source(
    (user, service): (&str, &str),
    project: &str,
    root: &Path,
    allow_unavailable: bool,
    identity: bool,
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
        let action = if identity {
            "identify-source"
        } else {
            "match-source"
        };
        let reply = check_repository(&context, action, input, deadline)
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
                if identity {
                    unavailable.get_or_insert(verification_error(&reply));
                    continue;
                }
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
        Some(error) if identity => Err(error.into()),
        Some("") => Err(MATCH_UNAVAILABLE.into()),
        Some(hint) => Err(format!("{MATCH_UNAVAILABLE} {hint}")),
        None => Ok(matched),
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
    let legacy = sources.iter().any(|s| {
        sources::is_active_source(s) && s["remoteKey"].is_string() && s["repository"].is_null()
    });
    let linked = sources.iter().any(|source| {
        sources::is_active_source(source)
            && (source["repository"]["id"].is_string() || source["repositoryIdentity"] == true)
    });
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
            Ok(candidate) if (linked || legacy) && remotes.as_ref().is_ok_and(|keys| !keys.is_empty())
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
    if reply["private"] == true {
        if !source["repository"].is_null()
            || !reply["remoteKey"].is_string()
            || !reply["bindingRevision"]
                .as_u64()
                .is_some_and(|revision| revision > 0)
            || !reply["repository"]["id"].is_string()
        {
            return Err("Repository identity changed. Refresh this project.".into());
        }
        // A private match grants no permission to publish repository metadata.
        source["repositoryIdentity"] = json!(true);
        source["repositoryRevision"] = reply["bindingRevision"].clone();
        source["remoteKey"] = reply["remoteKey"].clone();
        return Ok(());
    }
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
    verify_checkout(context, project, source, root, previous, false).await
}

pub(super) async fn verify_checkout(
    context: (&str, &str),
    project: &str,
    source: &Value,
    root: &Path,
    previous: Option<&str>,
    private: bool,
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
    if private {
        // Prefer a proven pin over a fork or a previously cloned upstream.
        if let Some(index) = names
            .iter()
            .position(|name| remote_key(name).as_deref() == source["remoteKey"].as_str())
        {
            names.swap(0, index);
        }
    }
    let mut fallback = json!({"state":"different","checkoutRemote":names.first()});
    let deadline = Instant::now() + 2 * CHECK_TIMEOUT;
    for name in names.into_iter().take(MAX_REMOTE_CHECKS) {
        let mut input = json!({"projectId":project,"sourceId":source["id"],"remote":name});
        if let Some(previous) = previous {
            input["previousRemote"] = json!(previous);
        }
        let action = if private {
            "identify-folder"
        } else {
            "verify-source"
        };
        let mut reply = check_repository(&context, action, input, deadline).await?;
        reply["checkoutRemote"] = json!(name);
        if matches!(
            reply["state"].as_str(),
            Some("verified" | "repairable" | "confirm")
        ) {
            if crate::indexer::folder_identity(root)? != folder
                || github_checkout_identity(root)? != git
                || !github_source_remotes(root)?.contains(&name)
            {
                return Err("This checkout changed. Choose the folder again.".into());
            }
            if reply["state"] != "confirm" {
                return Ok(reply);
            }
        }
        match reply["state"].as_str() {
            Some("unavailable") if reply["reason"] == "retry" => return Ok(reply),
            Some("unavailable") => fallback = reply,
            Some("confirm") if fallback["state"] == "different" => fallback = reply,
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
    if (reply["private"] == true
        && (source["repositoryIdentity"] != true || source["remoteKey"] != reply["remoteKey"]))
        || (reply["private"] != true && source["repository"]["id"] != reply["repository"]["id"])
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
    let private = input["identity"] == true || input["confirm"] == true;
    context.check()?;
    let selected = source(context, project_id, source_id)?;
    let private = selected["repositoryIdentity"] == true
        || (private && selected["repository"]["id"].is_null() && selected["remoteKey"].is_string());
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
                        && (source["repository"]["id"].is_string()
                            || source["repositoryIdentity"] == true)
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
                if (selected["repository"]["id"].is_null()
                    && selected["repositoryIdentity"] != true)
                    || !remote_keys(&root).is_ok_and(|keys| keys.len() > 1)
                {
                    return Ok(suggestion);
                }
                // A second remote can still verify the selected linked repository.
                local_alternate = Some(suggestion);
            }
        }
        if previous.is_none() && (private || project["role"] == "owner") {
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
        Ok(()) => match verify_checkout(
            scope,
            project_id,
            &selected,
            &root,
            previous.as_deref(),
            private,
        )
        .await
        {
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
        if reply["state"] == "repairable" || reply["state"] == "confirm" {
            reply["expectedRemoteKey"] = reply["remoteKey"].clone();
            reply["expectedRevision"] = reply["bindingRevision"].clone();
            reply["previousRemote"] = previous
                .as_deref()
                .map_or_else(|| reply["checkoutRemote"].clone(), |remote| json!(remote));
        } else if selected["repositoryIdentity"] != true
            && !matches!(reply["state"].as_str(), Some("verified" | "different"))
            && previous.is_none()
            && selected["repository"]["id"].is_null()
            && sources::matches_current_remote(&selected, &root)
        {
            reply = json!({"state":"verified"});
        }
        if lookup_alternate
            && matches!(
                reply["state"].as_str(),
                Some("different" | "needs-owner" | "confirm" | "unavailable")
            )
        {
            let alternate =
                match matching_source(scope, project_id, &root, false, input["identity"] == true)
                    .await
                {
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
    let repaired = if private {
        if input["confirm"] != true
            || input["remote"] != remote
            || reply["state"] != "confirm"
            || selected["remoteKey"] != expected_key
            || reply["bindingRevision"] != expected_revision
        {
            return Err("The folder or repository changed. Review the connection again.".into());
        }
        context
            .api(
                "remember-folder",
                json!({"projectId":project_id,"sourceId":source_id,"remote":remote,
            "expectedRemoteKey":expected_key,"expectedRevision":expected_revision,
            "expectedRepositoryId":expected_repository,"confirm":true}),
            )
            .await?
    } else {
        let previous = match previous.as_deref() {
            Some(previous) => previous,
            None if remote_key(remote).as_deref() == Some(expected_key) => remote,
            _ => {
                return Err(
                    "Enter this source’s previous GitHub repository before repairing it".into(),
                )
            }
        };
        context
            .api(
                "repair-source",
                json!({"projectId":project_id,"sourceId":source_id,"remote":remote,
                "previousRemote":previous,"expectedRemoteKey":expected_key,
                "expectedRevision":expected_revision,"expectedRepositoryId":expected_repository}),
            )
            .await?
    };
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

// A remembered GitHub ID is private to the service. Record only the verified
// checkout and the binding revision on this Mac, never a public repository link.
pub(crate) async fn connect_private(
    scope: (&str, &str),
    project: &str,
    source: &mut Value,
    root: &Path,
    owner: bool,
) -> Result<()> {
    let previous = original_remote(source, root);
    let git = github_checkout_identity(root)?;
    let mut reply =
        verify_checkout(scope, project, source, root, previous.as_deref(), true).await?;
    let remote = reply["checkoutRemote"].clone();
    match reply["state"].as_str() {
        Some("repairable") if owner => {
            let context = Context {
                user: scope.0.into(),
                service: scope.1.into(),
            };
            let mut input = json!({"projectId":project,"sourceId":source["id"],"remote":remote,
                "expectedRemoteKey":source["remoteKey"],"expectedRevision":reply["bindingRevision"],
                "expectedRepositoryId":reply["repository"]["id"]});
            if let Some(previous) = previous {
                input["previousRemote"] = json!(previous);
            }
            let registered = context.api("remember-folder", input).await?;
            if registered["state"] != "verified"
                || registered["repository"]["id"] != reply["repository"]["id"]
                || registered["remoteKey"] != source["remoteKey"]
                || registered["private"] != true
            {
                return Err(verification_error(&registered).into());
            }
            reply = registered;
            reply["checkoutRemote"] = remote;
            reply_source(source, &reply)?;
        }
        Some("verified") => {}
        Some("confirm" | "repairable") => return Err(CHOOSE_SOURCE.into()),
        Some("different") => return Err(sources::PIN_MISMATCH.into()),
        _ => return Err(verification_error(&reply).into()),
    }
    apply_verified(source, &reply, &remote_keys(root)?, root, &git)
}

pub(crate) const ALREADY_CONNECTED: &str =
    "This repository already syncs from another folder on this Mac.";
pub(crate) const SAME_NAME: &str = "Several sources have this name. Choose the intended source.";
pub(crate) const DIFFERENT_SOURCE: &str =
    "The existing folder with this name belongs to another repository.";
pub(crate) const CHOOSE_SOURCE: &str =
    "Choose the project folder that should keep this repository’s history.";

pub(crate) async fn github_connected(scope: (&str, &str)) -> Result<bool> {
    let context = Context {
        user: scope.0.into(),
        service: scope.1.into(),
    };
    Ok(context.api("status", json!({})).await?["connected"] == true)
}

pub(crate) async fn remember_private(
    scope: (&str, &str),
    project: &str,
    source: &mut Value,
) -> Result<()> {
    let root = PathBuf::from(source["path"].as_str().ok_or("Missing checkout")?);
    if !github_source_remotes(&root)?
        .iter()
        .any(|name| remote_key(name).as_deref() == source["remoteKey"].as_str())
    {
        return Ok(());
    }
    connect_private(scope, project, source, &root, true).await
}

pub(super) fn attachment_result(
    db: &rusqlite::Connection,
    id: &str,
    path: &str,
    result: Result<bool>,
) -> Result<Value> {
    let project = crate::governance::project(db, id)?;
    let sources = project["sources"]
        .as_array()
        .ok_or("Missing project folders")?;
    let error = match result {
        Ok(_) => {
            let root = sources::selectable_root(path)?;
            let source = sources
                .iter()
                .find(|source| {
                    source["path"].as_str().map(Path::new) == Some(&root)
                        && sources::is_active_source(source)
                })
                .ok_or("The folder changed. Select it again.")?;
            let sync_after =
                sources::sync_after(db, id, source["id"].as_str().ok_or("Missing source")?)?;
            return Ok(json!({"state":"connected","syncAfter":sync_after}));
        }
        Err(error) => error,
    };
    if error == ALREADY_CONNECTED {
        return Ok(json!({"state":"already-connected","message":error}));
    }
    let reason = match error.as_str() {
        ACCESS => Some("github-access"),
        SIGN_IN => Some("github-sign-in"),
        RETRY | MATCH_UNAVAILABLE => Some("retry"),
        _ if sync::temporary_service_failure(&error) => Some("retry"),
        _ => None,
    };
    if let Some(reason) = reason {
        return Ok(json!({"state":"unavailable","reason":reason,"message":error}));
    }
    if matches!(
        error.as_str(),
        CHOOSE_SOURCE | AMBIGUOUS | SAME_NAME | DIFFERENT_SOURCE
    ) {
        let root = sources::selectable_root(path)?;
        let remotes = remote_keys(&root);
        let name = root.file_name().and_then(|n| n.to_str());
        let can_create = matches!(error.as_str(), CHOOSE_SOURCE | DIFFERENT_SOURCE)
            && project["role"] == "owner";
        let choices: Vec<_> = sources
            .iter()
            .filter(|s| {
                sources::is_active_source(s)
                    && match error.as_str() {
                        SAME_NAME => s["name"].as_str() == name && s["path"].is_null(),
                        AMBIGUOUS => {
                            sources::same_repository(s, &remotes)
                                || s["repositoryIdentity"] == true
                                || s["repository"]["id"].is_string()
                        }
                        CHOOSE_SOURCE => {
                            s["repository"].is_null()
                                && s["repositoryIdentity"] != true
                                && s["remoteKey"].is_string()
                        }
                        _ => false,
                    }
            })
            .map(|s| json!({"id":s["id"],"name":s["name"]}))
            .collect();
        if can_create || !choices.is_empty() {
            return Ok(
                json!({"state":"choose","message":error,"sources":choices,"canCreate":can_create}),
            );
        }
    }
    Ok(json!({"state":"error","message":error}))
}
