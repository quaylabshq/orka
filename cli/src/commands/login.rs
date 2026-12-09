use super::{describe_expiry, describe_grant, now, Output};
use crate::api::{self, Api};
use crate::config::{self, Session};
use crate::credentials::{self, Secret, Vault};
use crate::error::{Error, Result};
use reqwest::Method;
use serde_json::json;

const TICKET_REFUSED: &str =
    "That ticket is used, expired or unknown. Ask your assistant for a new one.";

/// The platform the service records with a sign-in: Rust's names, which are
/// `macos`, `linux` and `windows` on the supported systems.
pub fn platform() -> &'static str {
    std::env::consts::OS
}

pub fn login(
    ticket: String,
    server: Option<String>,
    label: Option<String>,
    replace: bool,
) -> Result<Output> {
    let ticket = ticket.trim().to_owned();
    if !credentials::is_ticket(&ticket) {
        return Err(Error::usage(
            "That isn't a thencee ticket. Tickets start with thencee_ticket_; ask your assistant for one.",
        ));
    }
    let server = match server {
        Some(raw) => config::server(&raw)?,
        None => credentials::server_variable()?.unwrap_or_else(|| config::DEFAULT_SERVER.into()),
    };
    let label = label.map(|label| label.trim().to_owned());
    if label
        .as_ref()
        .is_some_and(|label| label.chars().count() > 64)
    {
        return Err(Error::usage("--label can be at most 64 characters."));
    }
    let mut config = config::load()?;
    if let Some(current) = &config.session {
        if current.server != server && !replace {
            return Err(Error::failed(format!(
                "thencee is signed in to {} already. To sign in to {server} instead, run the command again with --replace.",
                current.server
            )));
        }
    }

    let mut body =
        json!({"ticket":ticket,"platform":platform(),"clientVersion":env!("CARGO_PKG_VERSION")});
    if let Some(label) = label.as_ref().filter(|label| !label.is_empty()) {
        body["label"] = json!(label);
    }
    let reply = Api::new(&server, None)?
        .send(Method::POST, "/v2/cli/login", Some(&body))
        .map_err(|(_, error)| error)?;
    match (reply.status, reply.body["code"].as_str()) {
        (200 | 201, _) => {}
        (400, Some("invalid_ticket")) => return Err(Error::sign_in(TICKET_REFUSED)),
        (404, _) => {
            return Err(Error::failed(
                "This server doesn't offer thencee sign-in yet.",
            ))
        }
        (429, _) => return Err(Error::failed("Too many sign-ins; try again later.")),
        (status, _) => return Err(api::failure(status, &reply.body)),
    }
    let granted = &reply.body;
    let credential = granted["credential"]
        .as_str()
        .filter(|credential| credentials::is_credential(credential))
        .ok_or("The server returned an invalid credential")?;
    let secret = Secret::new(credential.to_owned());
    let account = granted["accountId"]
        .as_str()
        .ok_or("The server didn't say which account signed in")?
        .to_owned();
    let expires_at = granted["expiresAt"]
        .as_str()
        .ok_or("The server didn't say when the sign-in expires")?
        .to_owned();
    let signed_in = Api::new(&server, Some(&secret))?;
    let revoke_new = || {
        let _ = signed_in.send(Method::DELETE, "/v2/cli/credential", None);
    };

    let keyring = credentials::system_keyring();
    let vault = Vault::new(keyring.as_ref());
    let mut warnings = Vec::new();
    if let Some(current) = &config.session {
        if current.server == server && current.account_id != account && !replace {
            revoke_new();
            return Err(Error::failed(format!(
                "thencee is signed in to {server} as account {} already. This ticket is for account {account}. Run the command again with --replace to switch.",
                current.account_id
            )));
        }
        // The new sign-in replaces the old one, which is revoked if possible.
        if let Ok(Some(old)) = vault.load(current.store) {
            if old != secret {
                match Api::new(&current.server, Some(&old))?.send(
                    Method::DELETE,
                    "/v2/cli/credential",
                    None,
                ) {
                    Ok(reply) if reply.status < 300 || reply.status == 401 => {}
                    _ => warnings.push(format!(
                        "Couldn't revoke the previous sign-in on {}. It stays valid until {} unless you revoke it in Cloud connections.",
                        current.server,
                        describe_expiry(&current.expires_at)
                    )),
                }
            }
        }
    }
    let store = match vault.save(&secret) {
        Ok(store) => store,
        Err(error) => {
            revoke_new();
            return Err(error);
        }
    };
    let display_name = signed_in
        .get("/v2/profile")
        .ok()
        .and_then(|profile| profile["displayName"].as_str().map(str::to_owned));
    let grant = granted["grant"].clone();
    config.session = Some(Session {
        server: server.clone(),
        account_id: account.clone(),
        display_name: display_name.clone(),
        credential_id: granted["credentialId"].as_str().map(str::to_owned),
        expires_at: expires_at.clone(),
        grant: grant.clone(),
        label: label.filter(|label| !label.is_empty()),
        store,
        signed_in_at: now(),
        checked_at: Some(now()),
    });
    config::save(&config)?;
    if credentials::token_variable_set() {
        warnings.push(format!(
            "{} is set, so thencee keeps using it instead of this sign-in until you unset it.",
            credentials::TOKEN_VARIABLE
        ));
    }

    let who = display_name
        .as_deref()
        .map(|name| format!("{name} ({account})"))
        .unwrap_or_else(|| format!("account {account}"));
    let mut text = format!(
        "Signed in to {server} as {who}.\nAccess: {}.\nExpires {}. thencee doesn't renew it; ask your assistant for a new ticket before then.\nThe credential is stored in {}.\n",
        describe_grant(&grant),
        describe_expiry(&expires_at),
        store.describe()
    );
    for warning in &warnings {
        text.push_str(&format!("Note: {warning}\n"));
    }
    Ok(Output::new(
        text,
        json!({
            "server": server,
            "accountId": account,
            "displayName": display_name,
            "credentialId": granted["credentialId"],
            "expiresAt": expires_at,
            "grant": grant,
            "store": store,
            "warnings": warnings,
        }),
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn platforms_use_plain_names() {
        assert!(["macos", "linux", "windows"].contains(&super::platform()));
    }
}
