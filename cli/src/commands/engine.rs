//! Run the optional native sync companion in an app-less linked checkout.

use super::{
    current_checkout, daemon::checkout_matches, only_me, projects, pull, sync, Output, Signed,
};
use crate::{
    apply, config, desktop,
    error::{Error, Result},
    paths,
};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};
use uuid::Uuid;

const CONTRACT: u64 = 1;

pub(super) fn run(
    options: &sync::SyncOptions,
    wait: Option<u16>,
    json_mode: bool,
) -> Result<Output> {
    desktop::refuse_writes()?;
    let root = current_checkout()?;
    let link = pull::need_link(&root)?;
    if options
        .project
        .as_ref()
        .is_some_and(|target| target != &link.project_id)
    {
        return Err(Error::failed(
            "This checkout is linked to a different project.",
        ));
    }
    let mut signed = Signed::load(Some(&link.server))?;
    sync::scope(&mut signed, options)?;
    run_link(
        &link,
        &mut signed,
        options.publish,
        wait.unwrap_or(300),
        !json_mode,
        || Ok(()),
    )
}

pub(super) fn run_link(
    link: &config::Link,
    signed: &mut Signed,
    publish: bool,
    wait: u16,
    review: bool,
    before_apply: impl FnOnce() -> Result<()>,
) -> Result<Output> {
    desktop::refuse_writes()?;
    let root = Path::new(&link.root);
    let account = signed
        .account()?
        .ok_or("The saved sign-in did not identify an account.")?;
    let origin = signed.credential.server.clone();
    let credential = signed
        .saved_session()
        .and_then(|session| session.credential_id.as_deref())
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or("The standalone engine needs a saved thencee sign-in. Sign in with a new ticket.")?;
    pull::check_link(link, signed, &account)?;
    sync::check_project_grant(signed, &account, &link.project_id)?;

    let binary = verify_companion()?;
    if review {
        only_me::review_before_full_sync(&signed.api, &signed.grant, false)?;
    }
    let device = signed.device()?;
    let record = apply::record_folder(root)?;
    if std::fs::symlink_metadata(&record).is_ok_and(|metadata| !metadata.is_dir()) {
        return Err(Error::failed(
            "The standalone engine needs a local Git checkout record.",
        ));
    }
    let _lock =
        apply::hold(root)?.ok_or("The standalone engine needs a checkout with file locking.")?;
    desktop::refuse_writes()?;
    sync::check_project_grant(signed, &account, &link.project_id)?;
    let catalog = projects(&signed.api)?;
    let project = catalog
        .iter()
        .find(|project| project["id"] == link.project_id)
        .ok_or("The linked project is unavailable to this sign-in.")?;
    if config::link_for(root)?.as_ref() != Some(link) || !checkout_matches(link, root, project) {
        return Err(Error::failed(
            "This checkout no longer matches its link. Run thencee link again.",
        ));
    }
    before_apply()?;
    let binding = &link
        .checkout_binding
        .as_ref()
        .ok_or("Link this checkout again first.")?
        .fingerprint;
    let connection = signed.grant["connectionId"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
        .ok_or("The service did not confirm an assistant connection for this sign-in.")?;
    let owner = json!({"account":account,"origin":origin,"project":link.project_id,"source":link.source_id,"binding":binding,"connection":connection.to_string()});
    claim(root, &owner)?;
    let mut request = owner;
    request["checkout"] = json!(root);
    request["credential"] = json!(credential.to_string());
    request["device"] = json!(device);
    request["bearer"] = json!(signed.credential.secret.expose());
    request["publish"] = json!(publish);
    request["wait"] = json!(wait);

    let mut child = sanitized_command(&binary)
        .arg("--thencee-engine")
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| Error::failed("Couldn't start the standalone thencee engine."))?;
    let write = serde_json::to_writer(child.stdin.take().expect("piped stdin"), &request);
    let output = child
        .wait_with_output()
        .map_err(|_| Error::failed("Couldn't read the standalone thencee engine result."))?;
    write.map_err(|_| Error::failed("Couldn't send the standalone thencee engine request."))?;
    let mut body: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| Error::failed("The standalone thencee engine returned an invalid result."))?;
    body["mode"] = json!("standalone-engine");
    if !output.status.success() || body["ok"] != true {
        let detail = body["error"]
            .as_str()
            .filter(|detail| !crate::error::may_hold_secret(detail));
        let detail =
            detail.unwrap_or("The standalone thencee engine could not finish this project.");
        let error = Error::failed(detail);
        return Ok(Output::new(format!("{detail}\n"), body).failing(error));
    }
    let row = &body["projects"][0];
    if row["id"] != link.project_id {
        return Err(Error::failed(
            "The standalone thencee engine returned a different project.",
        ));
    }
    let mut summary = format!("{} pulled, {} pushed.\n", row["pulled"], row["pushed"]);
    if let Some(capture) = body["onlyMeCaptureError"].as_str() {
        summary.push_str(capture);
        summary.push('\n');
    }
    Ok(Output::new(summary, body))
}

pub(super) fn verify_companion() -> Result<PathBuf> {
    let binary = companion()?;
    let mut command = sanitized_command(&binary);
    let version = command
        .arg("--thencee-engine-version")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| serde_json::from_slice::<Value>(&output.stdout).ok());
    if version
        .as_ref()
        .and_then(|value| value["standaloneSync"].as_u64())
        != Some(CONTRACT)
    {
        return Err(Error::failed(
            "This thencee engine has an incompatible version.",
        ));
    }

    Ok(binary)
}

fn claim(root: &Path, owner: &Value) -> Result<()> {
    let marker = owner_file(root)?;
    match paths::read_json::<Value>(&marker)? {
        Some(previous) if &previous != owner => {
            return Err(Error::failed(
                "The standalone engine already owns this checkout for another link.",
            ));
        }
        Some(_) => (),
        None => {
            if apply::load(root)?.is_some() {
                return Err(Error::failed("Use a fresh linked checkout for the standalone engine. This checkout has a lightweight pull record."));
            }
            paths::write_json(&marker, owner)?;
        }
    }
    Ok(())
}

fn owner_file(root: &Path) -> Result<PathBuf> {
    Ok(apply::record_folder(root)?.join("engine.json"))
}

pub(super) fn check_basic_owner(root: &Path) -> Result<()> {
    if is_managed(root)? {
        return Err(Error::failed(
            "The standalone engine manages this checkout. Run thencee sync --engine.",
        ));
    }
    Ok(())
}

pub(super) fn is_managed(root: &Path) -> Result<bool> {
    Ok(owner_file(root)?.exists())
}

fn companion() -> Result<PathBuf> {
    let current = std::env::current_exe()
        .and_then(|path| paths::canonical(&path))
        .map_err(|_| Error::failed("Can't find the thencee executable."))?;
    let binary = current.with_file_name(if cfg!(windows) {
        "thencee-engine.exe"
    } else {
        "thencee-engine"
    });
    if paths::canonical(&binary).is_ok_and(|path| path == binary && path.is_file()) {
        return Ok(binary);
    }
    Err(Error::failed(
        "Install the optional thencee engine package for this platform.",
    ))
}

fn sanitized_command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .env_remove("THENCEE_TOKEN")
        .env_remove("THENCEE_SERVER")
        .env_remove("ORKA_TEST_HOME");
    command
}
