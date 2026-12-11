//! Background sync refreshes linked checkouts for one saved sign-in. Each
//! scheduler tick is independent, including errors and sign-in changes.

use super::{checkout_of, now, pull, sync, Output, Signed};
use crate::{
    args::DaemonAction,
    config::{self, Config, Link},
    daemon_service::Scheduler,
    desktop,
    error::{Error, Kind, Result},
    paths,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{File, OpenOptions, TryLockError},
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct Setup {
    server: String,
    account: String,
    device: String,
    binary: PathBuf,
}

impl Setup {
    fn check_sign_in(&self, config: &Config) -> Result<()> {
        let session = config.session.as_ref().ok_or_else(|| {
            Error::sign_in("Background sync is paused. Sign in with thencee again.")
        })?;
        if session.server != self.server || session.account_id != self.account {
            return Err(Error {
                kind: Kind::SignInMismatch,
                message:
                    "The saved account or service changed. Run `thencee daemon install` again."
                        .into(),
            });
        }
        Ok(())
    }

    fn allows(&self, link: &Link, grant: &Value) -> bool {
        link.server == self.server
            && link.account_id.as_deref() == Some(&self.account)
            && grant["projectIds"]
                .as_array()
                .is_some_and(|projects| projects.iter().any(|project| project == &link.project_id))
    }
}

pub fn daemon(action: DaemonAction) -> Result<Output> {
    let root = paths::state_root()?.join("daemon");
    let setup = root.join("setup.json");
    let last = root.join("last-run.json");
    if matches!(action, DaemonAction::Run) {
        return run(&root, &setup, &last);
    }

    let scheduler = Scheduler::user()?;
    if matches!(action, DaemonAction::Status) {
        let registered = scheduler.registered()?;
        let setup: Option<Setup> = paths::read_json(&setup)?;
        let summary: Option<Value> = paths::read_json(&last)?;
        let text = match (registered, setup.is_some()) {
            (true, true) => "Background sync is installed.",
            (false, true) => "Background sync is configured, but its scheduler job is unavailable.",
            (true, false) => {
                "The scheduler job is registered without a background sync configuration."
            }
            (false, false) => "Background sync is not installed.",
        };
        return Ok(Output::new(
            format!("{text}\n"),
            json!({"scheduler":scheduler.name(),"registered":registered,"configuration":setup,"lastRun":summary}),
        ));
    }

    let _lock =
        lock(&root, "setup.lock")?.ok_or("Another background sync setup is in progress.")?;
    if matches!(action, DaemonAction::Uninstall) {
        scheduler.uninstall()?;
        paths::remove_file(&setup)?;
        paths::remove_file(&last)?;
        return Ok(Output::new(
            "Background sync is uninstalled.\n",
            json!({"scheduler":scheduler.name(),"registered":false}),
        ));
    }

    desktop::refuse_writes()?;
    let mut signed = Signed::load_saved(config::load()?, true)?;
    let live = signed.refresh()?;
    let session = signed
        .config
        .session
        .as_ref()
        .ok_or_else(|| Error::sign_in("Background sync needs a saved thencee sign-in."))?;
    let account = session.account_id.clone();
    if Uuid::parse_str(&account).is_err() || live["accountId"] != account {
        return Err(Error {
            kind: Kind::SignInMismatch,
            message: "The service returned a different account for the saved thencee sign-in."
                .into(),
        });
    }
    let binary = current_binary()?;
    let settings = Setup {
        server: signed.credential.server.clone(),
        account,
        device: signed.device()?,
        binary,
    };
    settings.check_sign_in(&config::load()?)?;
    let previous: Option<Setup> = paths::read_json(&setup)?;
    paths::write_json(&setup, &settings)?;
    if let Err(error) = scheduler.install(&settings.binary) {
        if let Some(previous) = previous {
            paths::write_json(&setup, &previous)?;
        } else {
            paths::remove_file(&setup)?;
        }
        return Err(error);
    }
    Ok(Output::new(
        "Background sync is installed for your linked checkouts.\n",
        json!({"scheduler":scheduler.name(),"registered":true,"configuration":settings}),
    ))
}

fn current_binary() -> Result<PathBuf> {
    std::env::current_exe()
        .and_then(|path| paths::canonical(&path))
        .map_err(|e| Error::failed(format!("Can't locate this thencee executable: {e}")))
}

fn lock(root: &Path, name: &str) -> Result<Option<File>> {
    paths::private_dir(root)?;
    let mut options = OpenOptions::new();
    options.create(true).truncate(false).read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let file = options
        .open(root.join(name))
        .map_err(|e| Error::failed(format!("Can't open the background sync lock: {e}")))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(error) => Err(Error::failed(format!(
            "Can't lock background sync: {error}"
        ))),
    }
}

fn run(root: &Path, setup_path: &Path, last: &Path) -> Result<Output> {
    let Some(_lock) = lock(root, "worker.lock")? else {
        return Ok(Output::new(
            "Background sync is already running.\n",
            json!({"outcome":"already_running"}),
        ));
    };
    let Some(setup): Option<Setup> = paths::read_json(setup_path)? else {
        return Ok(Output::new(
            "Background sync is not installed.\n",
            json!({"outcome":"not_installed"}),
        ));
    };
    if setup.binary != current_binary()? {
        return Err(Error::failed(
            "Background sync was installed from a different executable. Run `thencee daemon install` again.",
        ));
    }

    let result = refresh(&setup, setup_path);
    let mut summary = match &result {
        Ok(output) => output.json.clone(),
        Err(error) => json!({"outcome":"failed","code":error.kind.code()}),
    };
    summary["finishedAt"] = json!(now());
    // An uninstall or replacement may have stopped this job while an HTTP
    // request was in flight. It owns no status in the new setup.
    if paths::read_json::<Setup>(setup_path)?.as_ref() == Some(&setup) {
        paths::write_json(last, &summary)?;
    }
    result
}

fn refresh(setup: &Setup, setup_path: &Path) -> Result<Output> {
    desktop::refuse_writes()?;
    let config = config::load()?;
    setup.check_sign_in(&config)?;
    let mut signed = Signed::load_saved(config, false)?;
    let live = signed.refresh()?;
    if live["accountId"] != setup.account {
        return Err(Error {
            kind: Kind::SignInMismatch,
            message: "The service returned a different account for background sync.".into(),
        });
    }
    if !live["grant"]["projectIds"].is_array() {
        return Err(Error::failed(
            "The service did not return a live project grant.",
        ));
    }

    let mut reports = Vec::new();
    let mut failure = None;
    let mut report_supported = None;
    for link in config::links()?
        .into_iter()
        .filter(|link| setup.allows(link, &signed.grant))
    {
        let selected = Path::new(&link.root);
        // A path may now point at a different checkout or a parent repository.
        // Only the exact, canonical root recorded by link can receive files.
        let Ok(root) = checkout_of(selected) else {
            continue;
        };
        if root != selected {
            continue;
        }
        let check = || -> Result<()> {
            desktop::refuse_writes()?;
            setup.check_sign_in(&config::load()?)?;
            if paths::read_json::<Setup>(setup_path)?.as_ref() != Some(setup)
                || config::link_for(&root)?.as_ref() != Some(&link)
                || checkout_of(&root)? != root
            {
                return Err(Error::failed(
                    "The background sync setup or checkout link changed.",
                ));
            }
            Ok(())
        };
        check()?;
        match pull::receive(&root, &link, &signed, &setup.account, true, false, check) {
            Ok(output) => {
                if output.error.is_some() {
                    failure.get_or_insert(Kind::Failed);
                }
                let supported =
                    report_supported.get_or_insert_with(|| sync::report_supported(&signed));
                if *supported {
                    sync::report_checkout(&signed, &setup.device, &link.project_id, &output);
                }
                reports.push(json!({
                    "projectId":link.project_id,
                    "outcome":if output.error.is_some() {"failed"} else if output.json["held"].as_array().is_some_and(|items| !items.is_empty()) {"held"} else {"synced"},
                    "held":output.json["held"].as_array().map_or(0, Vec::len),
                }));
            }
            Err(error) => {
                failure.get_or_insert(error.kind);
                reports.push(json!({"projectId":link.project_id,"outcome":"failed","code":error.kind.code()}));
            }
        }
    }
    let outcome = match (failure, reports.is_empty()) {
        (Some(_), _) => "failed",
        (None, true) => "idle",
        (None, false) => "finished",
    };
    let mut output = Output::new(
        format!(
            "Background sync checked {} linked checkouts.\n",
            reports.len()
        ),
        json!({"outcome":outcome,"projects":reports}),
    );
    if let Some(kind) = failure {
        output = output.failing(Error {
            kind,
            message: "At least one linked checkout could not sync. The scheduler will retry."
                .into(),
        });
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_linked_checkouts_in_the_live_grant_are_eligible() {
        let setup = Setup {
            account: "me".into(),
            server: "https://orka.example".into(),
            device: "device".into(),
            binary: PathBuf::new(),
        };
        let mut link = Link {
            root: "/checkout".into(),
            server: setup.server.clone(),
            account_id: Some(setup.account.clone()),
            project_id: "team".into(),
            project_name: "Team".into(),
            source_id: None,
            source_name: None,
            linked_at: String::new(),
        };
        let grant = json!({"projectIds":["team"]});
        assert!(setup.allows(&link, &grant));
        assert!(!setup.allows(&link, &json!({"projectIds":["different"]})));
        link.account_id = None;
        assert!(!setup.allows(&link, &grant));
        link.account_id = Some(setup.account.clone());
        link.server = "https://other.example".into();
        assert!(!setup.allows(&link, &grant));
    }

    #[test]
    fn another_worker_cannot_take_the_running_lock() {
        let home = tempfile::tempdir().unwrap();
        let first = lock(home.path(), "worker.lock").unwrap().unwrap();
        assert!(lock(home.path(), "worker.lock").unwrap().is_none());
        drop(first);
        assert!(lock(home.path(), "worker.lock").unwrap().is_some());
    }
}
