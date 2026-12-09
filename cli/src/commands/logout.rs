use super::{describe_expiry, Output};
use crate::api::Api;
use crate::config;
use crate::credentials::{self, Vault};
use crate::error::Result;
use reqwest::Method;
use serde_json::json;

pub fn logout() -> Result<Output> {
    let mut config = config::load()?;
    let token_set = credentials::token_variable_set();
    let token_note = format!(
        "{} is set; thencee doesn't revoke it. Unset it to stop using it, or revoke it in Cloud connections.",
        credentials::TOKEN_VARIABLE
    );
    let Some(session) = config.session.take() else {
        let mut text = String::from("thencee isn't signed in on this machine.\n");
        let mut warnings = Vec::new();
        if token_set {
            text.push_str(&format!("Note: {token_note}\n"));
            warnings.push(token_note);
        }
        return Ok(Output::new(
            text,
            json!({"signedOut":false,"revoked":false,"warnings":warnings}),
        ));
    };
    let keyring = credentials::system_keyring();
    let vault = Vault::new(keyring.as_ref());
    let mut warnings = Vec::new();
    let revoked = match vault.load(session.store) {
        Ok(Some(secret)) => {
            match Api::new(&session.server, Some(&secret))?.send(
                Method::DELETE,
                "/v2/cli/credential",
                None,
            ) {
                // 401: the credential had already expired or been revoked.
                Ok(reply) if reply.status < 300 || reply.status == 401 => true,
                Ok(reply) => {
                    warnings.push(format!(
                        "{} refused to revoke the credential (HTTP {}). It stays valid until {} unless you revoke it in Cloud connections.",
                        session.server,
                        reply.status,
                        describe_expiry(&session.expires_at)
                    ));
                    false
                }
                Err((_, error)) => {
                    warnings.push(format!(
                        "{error} The credential stays valid until {} unless you revoke it in Cloud connections.",
                        describe_expiry(&session.expires_at)
                    ));
                    false
                }
            }
        }
        Ok(None) => false,
        Err(error) => {
            warnings.push(error.message);
            false
        }
    };
    warnings.extend(vault.delete()?);
    config::save(&config)?;
    if token_set {
        warnings.push(token_note);
    }
    let mut text = format!("Signed out of {}.\n", session.server);
    if revoked {
        text.push_str("The credential was revoked.\n");
    }
    for warning in &warnings {
        text.push_str(&format!("Note: {warning}\n"));
    }
    Ok(Output::new(
        text,
        json!({"signedOut":true,"server":session.server,"revoked":revoked,"warnings":warnings}),
    ))
}
