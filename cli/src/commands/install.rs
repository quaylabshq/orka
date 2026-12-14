//! `thencee install` and `thencee uninstall`: the pinned copy in
//! `~/.thencee/bin` that prompt hooks and background sync run.

use super::{daemon, Output};
use crate::{
    error::{Error, Result},
    hooks, paths,
    pin::{self, Change},
};
use serde_json::{json, Value};
use std::cmp::Ordering;

pub fn install(force: bool) -> Result<Output> {
    let pinned = pin::install(force)?;
    let version = &pinned.record.thencee.version;
    let running = pin::version();
    let path = paths::display(&pinned.binary);
    if pinned.damaged {
        return Err(Error::failed(format!(
            "The pinned thencee {version} at {path} is damaged. Run `thencee install` with thencee {version} or later, or `thencee install --force`."
        )));
    }
    let mut lines = vec![match (pinned.change, &pinned.previous) {
        (Some(Change::Repaired), _) => format!("Repaired the pinned thencee {version} at {path}."),
        (Some(_), Some(previous)) if previous != version => {
            format!("Pinned thencee {version} at {path}, in place of {previous}.")
        }
        (Some(_), _) => format!("Pinned thencee {version} at {path}."),
        (None, _) if pin::compare(&running, version) == Some(Ordering::Less) => format!(
            "thencee {version}, which is newer than this {running}, stays pinned at {path}. Use --force to pin {running}."
        ),
        (None, _) => format!("thencee {version} is pinned at {path}."),
    }];
    if let (Some(_), Some(engine)) = (pinned.engine_change, &pinned.record.engine) {
        lines.push(format!("Pinned its engine {} beside it.", engine.version));
    }

    // Hooks and background sync that an earlier thencee set up run npm's
    // copy, which npm can move or remove. They move to the pinned one.
    let mut failed = false;
    let mut moved_hooks = Vec::new();
    for moved in hooks::retarget(&pinned.binary)? {
        let checkout = paths::display(&moved.root);
        let provider = moved.provider.name();
        match &moved.error {
            None => lines.push(format!(
                "The {provider} prompt hook in {checkout} now runs it."
            )),
            Some(error) => {
                failed = true;
                lines.push(format!(
                    "Couldn't move the {provider} prompt hook in {checkout}: {error}"
                ));
            }
        }
        moved_hooks.push(json!({"checkout":checkout,"provider":provider,"error":moved.error}));
    }
    let background = match daemon::retarget(&pinned)? {
        daemon::Retarget::NotInstalled => "not_installed",
        daemon::Retarget::Current => "current",
        daemon::Retarget::Moved => {
            lines.push("Background sync now runs it.".into());
            "moved"
        }
        daemon::Retarget::NeedsEngine => {
            lines.push(
                "Background sync runs the engine, which isn't pinned, so it stays as it is. Run thencee-full install to move it."
                    .into(),
            );
            "needs_engine"
        }
    };
    let mut text = lines.join("\n");
    text.push('\n');
    let output = Output::new(
        text,
        json!({
            "path":path,
            "version":version,
            "previous":pinned.previous,
            "change":pinned.change.map(Change::key),
            "engine":pinned.record.engine.as_ref().map(|engine| &engine.version),
            "engineChange":pinned.engine_change.map(Change::key),
            "hooks":moved_hooks,
            "daemon":background,
        }),
    );
    Ok(if failed {
        output.failing(Error::failed(
            "Some prompt hooks couldn't move to the pinned copy.",
        ))
    } else {
        output
    })
}

pub fn uninstall() -> Result<Output> {
    let binary = pin::binary()?;
    let hooks = hooks::running(&binary)?;
    let background = daemon::runs(&binary)?;
    let removed = pin::remove()?;
    let folder = paths::display(&removed.folder);
    let mut lines = vec![if removed.found {
        format!("Removed the pinned thencee and {folder}.")
    } else {
        format!("Nothing is pinned in {folder}.")
    }];
    for file in &removed.left {
        lines.push(format!(
            "{} is running, so it stays. Remove it once it stops.",
            paths::display(file)
        ));
    }
    if removed.found && (background || !hooks.is_empty()) {
        lines.push("These ran it, and can't start until you run thencee install again:".into());
        if background {
            lines.push("  background sync, which thencee daemon uninstall removes".into());
        }
        for (root, provider) in &hooks {
            let provider = provider.name();
            lines.push(format!(
                "  the {provider} prompt hook in {}, which thencee hook remove {provider} there removes",
                paths::display(root)
            ));
        }
    }
    let mut text = lines.join("\n");
    text.push('\n');
    Ok(Output::new(
        text,
        json!({
            "removed":removed.found,
            "folder":folder,
            "left":removed.left.iter().map(|file| paths::display(file)).collect::<Vec<_>>(),
            "daemon":background,
            "hooks":hooks
                .iter()
                .map(|(root, provider)| json!({"checkout":paths::display(root),"provider":provider.name()}))
                .collect::<Vec<Value>>(),
        }),
    ))
}
