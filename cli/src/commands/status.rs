use super::{days_left, describe_expiry, describe_grant, now, Output};
use crate::api::{Api, SIGN_IN_AGAIN};
use crate::config::{self, Link};
use crate::credentials::{self, Origin, SIGN_IN};
use crate::desktop;
use crate::error::{Kind, Result};
use crate::paths::display;
use serde_json::{json, Value};
use std::path::Path;

pub fn status() -> Result<Output> {
    let mut config = config::load()?;
    let links = config::links()?;
    let desktop = desktop::installed();
    let keyring = credentials::system_keyring();
    let mut lines = Vec::new();
    let mut json = json!({"links":links,"desktop":{"installed":desktop.is_some(),"path":desktop.as_deref().map(display)}});
    let Some(credential) = credentials::current(&config, keyring.as_ref())? else {
        lines.push(if config.session.is_some() {
            format!("The stored thencee credential is missing. {SIGN_IN}")
        } else {
            format!("Not signed in. {SIGN_IN}")
        });
        json["signedIn"] = json!(false);
        json["state"] = json!("signed_out");
        return Ok(finish(lines, json, &links, desktop.as_deref()).with_code(Kind::SignIn));
    };
    let session = config
        .session
        .clone()
        .filter(|_| credential.origin != Origin::Environment);
    let api = Api::new(&credential.server, Some(&credential.secret))?;
    let live = api.get("/v2/cli/credential");
    let mut account = session.as_ref().map(|session| session.account_id.clone());
    let mut expires_at = session.as_ref().map(|session| session.expires_at.clone());
    let mut grant = session
        .as_ref()
        .map(|session| session.grant.clone())
        .unwrap_or(Value::Null);
    let mut checked_at = session
        .as_ref()
        .and_then(|session| session.checked_at.clone());
    let state = match &live {
        Ok(live) => {
            if let Some(id) = live["accountId"].as_str() {
                account = Some(id.to_owned());
            }
            if let Some(expiry) = live["expiresAt"].as_str() {
                expires_at = Some(expiry.to_owned());
            }
            if !live["grant"].is_null() {
                grant = live["grant"].clone();
            }
            checked_at = Some(now());
            "live"
        }
        Err(error) if error.kind == Kind::SignIn => "revoked",
        Err(_) => "cached",
    };
    let expired = expires_at
        .as_deref()
        .and_then(days_left)
        .is_some_and(|days| days < 0);
    let state = if expired && state != "revoked" {
        "expired"
    } else {
        state
    };
    if state == "live" {
        if let Some(session) = config.session.as_mut().filter(|_| session.is_some()) {
            session.expires_at = expires_at.clone().unwrap_or_default();
            session.grant = grant.clone();
            session.checked_at = checked_at.clone();
            config::save(&config)?;
        }
    }

    lines.push(format!("Server: {}", credential.server));
    if let Some(account) = &account {
        let name = session
            .as_ref()
            .and_then(|session| session.display_name.as_deref());
        lines.push(match name {
            Some(name) => format!("Account: {name} ({account})"),
            None => format!("Account: {account}"),
        });
    }
    if !grant.is_null() {
        lines.push(format!("Access: {}", describe_grant(&grant)));
    }
    if let Some(expiry) = &expires_at {
        lines.push(format!("Expires: {}", describe_expiry(expiry)));
    }
    lines.push(format!("Credential: {}", credential.origin.describe()));
    match state {
        "live" => {}
        "revoked" => lines.push(SIGN_IN_AGAIN.into()),
        "expired" => lines.push(format!("This sign-in has expired. {SIGN_IN}")),
        _ => lines.push(match &checked_at {
            Some(at) => format!(
                "Couldn't reach {}; this is the cached state from {at}.",
                credential.server
            ),
            None => format!(
                "Couldn't reach {}; this is the cached state from sign-in.",
                credential.server
            ),
        }),
    }
    let days = expires_at.as_deref().and_then(days_left);
    if state == "live" || state == "cached" {
        if let Some(days) = days.filter(|days| (0..3).contains(days)) {
            lines.push(format!(
                "Warning: this sign-in expires {}. Ask your assistant for a new ticket and sign in again.",
                if days == 0 { "within a day".to_owned() } else { format!("in {days} day{}", if days == 1 { "" } else { "s" }) }
            ));
        }
    }
    json["signedIn"] = json!(state == "live" || state == "cached");
    json["state"] = json!(state);
    json["server"] = json!(credential.server);
    json["accountId"] = json!(account);
    json["displayName"] = json!(session
        .as_ref()
        .and_then(|session| session.display_name.clone()));
    json["expiresAt"] = json!(expires_at);
    json["expiresInDays"] = json!(days);
    json["grant"] = grant;
    json["credential"] = json!(credential.origin.key());
    json["checkedAt"] = json!(checked_at);
    let output = finish(lines, json, &links, desktop.as_deref());
    Ok(if matches!(state, "revoked" | "expired") {
        output.with_code(Kind::SignIn)
    } else {
        output
    })
}

fn finish(mut lines: Vec<String>, json: Value, links: &[Link], desktop: Option<&Path>) -> Output {
    if links.is_empty() {
        lines.push("Linked checkouts: none".into());
    } else {
        lines.push("Linked checkouts:".into());
        for link in links {
            lines.push(format!(
                "  {} → {} ({}){}",
                link.root,
                link.project_name,
                link.project_id,
                if link.server == json["server"].as_str().unwrap_or(&link.server) {
                    String::new()
                } else {
                    format!(" on {}", link.server)
                }
            ));
        }
    }
    lines.push(match desktop {
        Some(path) => format!(
            "Orka for Mac: installed ({}). It keeps folders in sync here, so `thencee link` and `thencee pull` are turned off.",
            display(path)
        ),
        None => "Orka for Mac: not installed".into(),
    });
    let mut text = lines.join("\n");
    text.push('\n');
    Output::new(text, json)
}
