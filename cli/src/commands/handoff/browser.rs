use super::{id, identity, lock, one_line, review_file, reviewed, Output};
use crate::{
    api::{self, Api, Delivery},
    commands::{linked_here, parse_time, Signed},
    config, credentials,
    error::{Error, Result},
    paths,
};
use orka_sync::session_redaction::SessionRedactor;
use reqwest::Method;
use serde_json::{json, Value};

const ROUTE: &str = "/v2/cli/handoffs";
const DISABLED: &str =
    "This service hasn't enabled browser handoffs for the CLI. Preview and export work locally.";
const AGAIN: &str =
    "The sign-in changed. Preview again with the intended account before creating a link.";
const UNKNOWN:&str="No confirmation. Check `thencee handoff list` before retrying the same command with --retry. A retry can replace a working unlisted link.";

fn discover(server: &str) -> Result<Value> {
    Api::new(server, None)?.get("/v2/instance")
}

fn browser(instance: &Value) -> Option<String> {
    if instance["cliBrowserHandoffs"] != 1 {
        return None;
    }
    let origin = config::server(instance["auth"]["browserOrigin"].as_str()?).ok()?;
    let url = reqwest::Url::parse(&origin).ok()?;
    (url.origin().ascii_serialization() == origin).then_some(origin)
}

pub(super) fn status() -> Result<Output> {
    let config = config::load()?;
    let linked = linked_here()?;
    let credential = credentials::current(
        &config,
        credentials::system_keyring().as_ref(),
        linked.as_deref(),
    )?;
    let server = match &credential {
        Some(c) => c.server.clone(),
        None => credentials::server_variable()?
            .or(linked)
            .or_else(|| config.session.as_ref().map(|s| s.server.clone()))
            .unwrap_or_else(|| config::DEFAULT_SERVER.into()),
    };
    let instance = discover(&server)?;
    let available = browser(&instance).is_some();
    let mut info = json!({"server":server,"local":true,"browser":available,"signedIn":credential.is_some(),"cliLogin":instance["cliLogin"]==1});
    let mut destinations = String::new();
    let message = if !available {
        DISABLED
    } else if let Some(c) = credential {
        let mut signed = Signed::from_credential(config, c)?;
        let live = signed.refresh()?;
        let grant = &live["grant"];
        info["accountId"] = live["accountId"].clone();
        info["projectIds"] = grant["projectIds"].clone();
        let projects = grant["projectIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| id(p.as_str()?).ok())
            .collect::<Vec<_>>();
        if !projects.is_empty() {
            destinations.push_str(&format!("Approved projects · {}\n", projects.join(", ")))
        }
        destinations.push_str(if grant["personal"] == true {
            "Only me access is enabled for unlisted links.\n"
        } else {
            "Unlisted links require Only me access.\n"
        });
        info["unlisted"] = json!(grant["personal"] == true && can_write(grant));
        info["canList"] = json!(grant["handoffs"] == true);
        info["canCreate"] = json!(can_write(grant));
        if can_write(grant) {
            "Browser handoffs are enabled. Project membership is checked when you publish."
        } else {
            "To publish, grant Read browser handoff links, Create browser handoffs and Save changes from the thencee CLI."
        }
    } else {
        credentials::SIGN_IN
    };
    Ok(Output::new(
        format!("Local preview and export work offline.\n{server}\n{message}\n{destinations}"),
        info,
    ))
}

fn can_write(grant: &Value) -> bool {
    grant["handoffs"] == true && grant["createHandoffs"] == true && grant["write"] == true
}

fn authorize(write: bool, review: Option<&super::Review>) -> Result<(Signed, String)> {
    let linked = linked_here()?;
    let mut signed = Signed::load(linked.as_deref())?;
    if let Some(r) = review {
        if r.identity.is_none() || identity(&signed.config, linked.as_deref())? != r.identity {
            return Err(AGAIN.into());
        }
    }
    let origin = browser(&discover(&signed.api.server)?).ok_or(DISABLED)?;
    let live = signed.refresh()?;
    if signed
        .saved_session()
        .is_some_and(|s| !s.matches_confirmation(&live))
    {
        return Err(AGAIN.into());
    }
    let grant = &live["grant"];
    if grant["handoffs"] != true {
        return Err("This sign-in needs Read browser handoff links access.".into());
    }
    if write && !can_write(grant) {
        return Err("This sign-in needs Create browser handoffs and CLI write access.".into());
    }
    Ok((signed, origin))
}

fn audience(project: Option<&str>) -> &'static str {
    if project.is_some() {
        "project"
    } else {
        "unlisted"
    }
}

fn audience_label(project: Option<&str>) -> String {
    project.map_or_else(
        || "Anyone with the link".into(),
        |p| format!("Signed-in members of project {p}"),
    )
}

fn unconfirmed() -> Output {
    Output::new(
        format!("{UNKNOWN}\n"),
        json!({"state":"unconfirmed","retryRequiresConfirmation":true}),
    )
    .failing(Error::failed(UNKNOWN))
}

// Trust only the advertised origin and the exact URL form for the chosen
// audience. A success code alone does not establish a usable link.
fn receipt<'a>(
    value: &'a Value,
    origin: &str,
    project: Option<&str>,
) -> Option<(&'a str, &'a str, &'a str)> {
    let key = value["id"].as_str()?;
    id(key).ok()?;
    let url = value["url"].as_str()?;
    let token = url.strip_prefix(&format!("{origin}/handoff/"))?;
    let valid = if project.is_some() {
        token == key
    } else {
        token.len() == 64 && token.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
    };
    let expires = value["expiresAt"].as_str()?;
    let created = parse_time(value["createdAt"].as_str()?)?;
    (valid && parse_time(expires)? > created).then_some((key, url, expires))
}

pub(super) fn create(key: &str, project: Option<String>, retry: bool) -> Result<Output> {
    let _lock = lock()?;
    let (mut review, mut snapshot) = reviewed(key)?;
    if !snapshot.fits() {
        return Err(
            "Too large for a browser link. Use `thencee handoff export` to save a local copy."
                .into(),
        );
    }
    let destination = project.as_deref().unwrap_or("unlisted");
    match review.destination.as_deref() {
        Some(previous) if previous != destination => {
            return Err("This review is bound to a different audience. Preview again.".into())
        }
        _ if review.unconfirmed && !retry => return Ok(unconfirmed()),
        _ if !review.unconfirmed && retry => {
            return Err(Error::usage("There is no uncertain submission to retry."))
        }
        _ => (),
    }
    if review.identity.is_none() {
        return Err(Error::sign_in("Check `thencee handoff status` and preview again after signing in. You can export this review offline."));
    }
    let file = review_file(key)?;
    if review.destination.is_none() {
        review.destination = Some(destination.into());
        paths::write_json(&file, &review)?;
    }
    let (signed, origin) = authorize(true, Some(&review))?;
    if let Some(project) = &project {
        if !signed.grant["projectIds"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|p| p == project))
        {
            return Err("This project isn't available to the current sign-in. Check `thencee handoff status`.".into());
        }
        snapshot.body["projectId"] = json!(project);
    } else if signed.grant["personal"] != true {
        return Err("Unlisted links require Only me access for this sign-in.".into());
    }
    let project = project.as_deref();
    let label = audience_label(project);
    snapshot.body["requestId"] = json!(key);
    snapshot.body["audience"] = json!(audience(project));
    review.unconfirmed = true;
    paths::write_json(&file, &review)?;
    let response = signed.api.send(Method::POST, ROUTE, Some(&snapshot.body));
    let reply = match response {
        Err((Delivery::Unconfirmed, _)) => return Ok(unconfirmed()),
        Ok(r) if r.status >= 500 || r.status == 408 => return Ok(unconfirmed()),
        Ok(r) if matches!(r.status, 200 | 201) => r.body,
        other => {
            if !retry {
                review.unconfirmed = false;
                paths::write_json(&file, &review)?;
            }
            let (state, error) = match other {
                Ok(r) => ("refused", api::failure(r.status, &r.body)),
                Err((_, e)) => ("unsent", e),
            };
            return Ok(Output::new(
                format!("No link confirmed. {error}\n"),
                json!({"state":state}),
            )
            .failing(error));
        }
    };
    let Some((handoff, url, expires)) = receipt(&reply, &origin, project) else {
        return Ok(unconfirmed());
    };
    // Preserve the receipt even when local cleanup fails.
    let _ = paths::remove_file(&file);
    let mut details = snapshot.details();
    details["state"] = json!("created");
    details["id"] = json!(handoff);
    details["audience"] = json!(audience(project));
    details["projectId"] = json!(project);
    details["url"] = json!(url);
    details["createdAt"] = reply["createdAt"].clone();
    details["expiresAt"] = json!(expires);
    let how = if project.is_some() {
        "Open in a browser and sign in."
    } else {
        "Keep the URL private. Listing won't show it again."
    };
    Ok(Output::new(format!("{label} · {} messages · expires {expires}\n{url}\n{how}\nRevoke with `thencee handoff revoke {handoff}`.\n",snapshot.count()),details))
}

pub(super) fn list() -> Result<Output> {
    let (signed, _) = authorize(false, None)?;
    let reply = signed.api.get(ROUTE)?;
    let invalid = "The service returned an unreadable handoff list.";
    let mut items = vec![];
    let mut text = String::new();
    for item in reply["items"].as_array().ok_or(invalid)? {
        let key = id(item["id"].as_str().ok_or(invalid)?)?;
        let project = match item.get("projectId") {
            Some(Value::Null) => None,
            Some(Value::String(p)) => Some(id(p)?),
            _ => return Err(invalid.into()),
        };
        let project = project.as_deref();
        let expires = item["expiresAt"].as_str().ok_or(invalid)?;
        parse_time(expires).ok_or(invalid)?;
        let title = SessionRedactor::text(&one_line(item["title"].as_str().ok_or(invalid)?));
        let count = item["messageCount"].as_u64().ok_or(invalid)?;
        text.push_str(&format!(
            "{key}  {title}  {}  {count} messages  expires {expires}\n",
            audience_label(project)
        ));
        items.push(json!({"id":key,"title":title,"audience":audience(project),"projectId":project,"messageCount":count,"expiresAt":expires}));
    }
    text.push_str(if items.is_empty() {
        "No active handoffs for this sign-in.\n"
    } else {
        "Revoke a link with `thencee handoff revoke <id>`. Secret URLs aren't shown again.\n"
    });
    Ok(Output::new(text, json!({"items":items})))
}

pub(super) fn revoke(key: &str) -> Result<Output> {
    let (signed, _) = authorize(true, None)?;
    let reply = signed
        .api
        .send(Method::DELETE, &format!("{ROUTE}/{key}"), None)
        .map_err(|(_, e)| e)?;
    if reply.status != 204 {
        return Err(api::failure(reply.status, &reply.body));
    }
    Ok(Output::new(
        format!("Revoked {key}. Previously downloaded copies remain.\n"),
        json!({"id":key,"state":"revoked"}),
    ))
}
