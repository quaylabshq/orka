use super::{current_checkout, linked_here, pull, Output, Signed};
use crate::{
    approvals, desktop,
    error::{Error, Result},
    layout, snapshot,
};
use serde_json::json;

pub fn approve(skill: &str, json: bool) -> Result<Output> {
    if !approvals::terminal(json) {
        return Err(Error::usage(
            "Run `thencee approve <skill>` in your own interactive terminal.",
        ));
    }
    desktop::refuse_writes()?;
    let mut signed = Signed::load(linked_here()?.as_deref())?;
    let root = current_checkout()?;
    let link = pull::need_link(&root)?;
    let account = signed
        .account()?
        .ok_or("The sign-in did not identify an account.")?;
    pull::check_link(&link, &signed, &account)?;
    if uuid::Uuid::parse_str(&link.project_id).is_err() {
        return Err(Error::failed(
            "This checkout's project ID is invalid. Run `thencee link` again.",
        ));
    }
    let snapshot = snapshot::fetch(&signed.api, &link.project_id)?;
    let plan = layout::plan(
        &root,
        &snapshot.resources,
        &json!(link.source_id),
        snapshot.governed,
    );
    approvals::approve(&signed.api.server, &account, &link, &plan.units, skill)
}
