//! Review the shared installation before intentionally retiring its Git copies.
//! Only this command may stage their removal. Pull and share leave them alone.

use super::{
    current_checkout, daemon::checkout_matches, engine, one_line, projects, pull, Output, Signed,
};
use crate::{
    apply, approvals, config, desktop, error::Result, files, global_skills, layout, paths, snapshot,
};
use chrono::Utc;
use orka_sync::skill_move;
use serde_json::{json, Value};
use std::fs;
use uuid::Uuid;

const STALE: &str =
    "This move preview expired or changed. Run thencee move-to-global again without --confirm.";

pub fn move_to_global(skill: &str, confirm: Option<&str>) -> Result<Output> {
    if desktop::installed().is_some() {
        return Err(crate::error::Error::desktop(
            "The desktop app manages shared skills on this machine. Open Skills and choose Move to global there.",
        ));
    }
    let root = current_checkout()?;
    let _checkout = apply::hold(&root)?.ok_or("Moving a skill needs checkout locking.")?;
    if engine::has_claim(&root)? {
        return Err("The standalone engine manages this checkout. Only checkouts managed by thencee pull can use this command.".into());
    }
    let link = pull::need_link(&root)?;
    let project = link.project_id.as_str();
    Uuid::parse_str(project).map_err(|_| "Invalid project. Run thencee link again.")?;
    let mut signed = Signed::load(Some(&link.server))?;
    let live = signed.refresh()?;
    let account = live["accountId"]
        .as_str()
        .ok_or("Sign in again to verify your account.")?;
    pull::check_link(&link, &signed, account)?;
    let grant = &live["grant"];
    if grant["write"] != true
        || !grant["projectIds"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|id| id == project))
        || grant["kinds"]
            .as_array()
            .is_some_and(|kinds| !kinds.iter().any(|kind| kind == "skill"))
    {
        return Err("This sign-in needs permission to write skills in the linked project.".into());
    }

    // As in pull, get the latest project state under the feed lock. The
    // cross-project installation lock is only needed for the local checks.
    let _feed = global_skills::hold_feed(project)?;
    let catalog = projects(&signed.api)?;
    let row = catalog
        .iter()
        .find(|row| row["id"] == project)
        .ok_or("The linked project is no longer available.")?;
    let resource = published_skill(&signed, &link, row, skill, confirm.is_some())?;
    let unit = layout::skill_unit(&resource)?;
    let store = global_skills::Store::open(&signed.api.server, account, project)?;
    if approvals::hold(
        &signed.api.server,
        account,
        project,
        std::slice::from_ref(&unit),
        true,
    )?
    .contains(&unit)
    {
        return Err(
            "Review this skill's scripts with thencee approve and pull it before moving it.".into(),
        );
    }
    let global = store.installed_skill(&unit, &signed.api.server, account)?;
    let review = skill_move::review(&root, &global, skill, &resource["files"])?;
    desktop::refuse_writes()?;
    if config::link_for(&root)?.as_ref() != Some(&link) || !checkout_matches(&link, &root, row) {
        return Err("This checkout no longer matches its link. Run thencee link again.".into());
    }
    if let Some(saved) = signed.saved_session() {
        if !saved.matches_confirmation(&live)
            || !config::load()?
                .session
                .as_ref()
                .is_some_and(|current| current.same_sign_in(saved))
        {
            return Err("The current sign-in changed. Review the skill again.".into());
        }
    }

    // One active preview per checkout and skill. Bind it to the exact
    // publication, sign-in and Git review, without storing any skill content.
    let key = files::digest(json!([root, skill]).to_string().as_bytes());
    let marker = paths::state_root()?.join(format!("skill-move-{key}.json"));
    let fingerprint = files::digest(
        json!([
            link,
            account,
            live["credentialId"],
            signed
                .saved_session()
                .map(|s| (&s.signed_in_at, &s.credential_id)),
            grant["connectionId"],
            resource["resourceId"],
            resource["source"],
            resource["revision"],
            review.fingerprint
        ])
        .to_string()
        .as_bytes(),
    );
    let tracked: Vec<_> = review
        .paths
        .iter()
        .map(|path| paths::display(path))
        .collect();
    let mut output = json!({
        "projectId": project, "resourceId": resource["resourceId"], "revision": resource["revision"],
        "paths": tracked, "globalPath": paths::display(&global),
    });
    let now = Utc::now().timestamp();
    let location = one_line(&paths::display(&global));
    let Some(token) = confirm else {
        let token = Uuid::new_v4().to_string();
        paths::write_json(
            &marker,
            &json!({"token":token,"fingerprint":fingerprint,"expires":now+600}),
        )?;
        output["status"] = json!("preview");
        output["previewToken"] = json!(token);
        let mut text = format!(
            "Keep the shared skill at {location}.\nStage these folders for removal in Git\n"
        );
        for path in &tracked {
            text.push_str(&format!("  {}\n", one_line(path)));
        }
        text.push_str(&format!(
            "No Git changes yet. Repeat this command within 10 minutes with --confirm {token}\n\
             Review and commit the staged removals yourself.\n"
        ));
        return Ok(Output::new(text, output));
    };
    if !fs::symlink_metadata(&marker).is_ok_and(|m| m.is_file() && m.len() < 1024) {
        return Err(STALE.into());
    }
    let saved = paths::read_json::<Value>(&marker)?.ok_or(STALE)?;
    if saved["token"] != token
        || saved["fingerprint"] != fingerprint
        || saved["expires"].as_i64().unwrap_or_default() <= now
    {
        return Err(STALE.into());
    }
    paths::remove_file(&marker)?;
    skill_move::apply(
        &root,
        &global,
        skill,
        &resource["files"],
        &review.fingerprint,
    )?;
    output["status"] = json!("moved");
    let text = format!(
        "Edit the shared skill at {location}.\n\
         Review and commit the staged removals in Git to finish the move for your team.\n"
    );
    Ok(Output::new(text, output))
}

fn published_skill(
    signed: &Signed,
    link: &config::Link,
    row: &Value,
    skill: &str,
    confirming: bool,
) -> Result<Value> {
    let project = link.project_id.as_str();
    let snapshot = snapshot::fetch(&signed.api, project, signed.saved_session())?;
    let source = json!(link.source_id);
    let mut matches = snapshot.resources.into_iter().filter(|item| {
        item["kind"] == "skill"
            && item["projectId"] == project
            && item["logicalPath"] == skill
            && item["sourceId"] == source
            && item["deleted"] == false
    });
    let resource = matches
        .next()
        .ok_or("Share the skill in this repository first, then pull the published version.")?;
    if matches.next().is_some()
        || resource["local"] == true
        || resource["revision"].as_u64().unwrap_or_default() == 0
    {
        return Err("Couldn't identify a single published skill in this repository.".into());
    }
    if row["knowledgeRole"] == "consumer"
        || resource["access"]["mode"] == "hidden"
        || (row["role"] != "owner" && resource["access"]["mode"] != "publish")
    {
        return Err("You need permission to publish this skill before moving it.".into());
    }
    if confirming {
        // The selected item may have changed while paging through the feed.
        let checked = signed.api.post(
            "/v2/governance/action",
            &json!({"action":"installation", "input":{
                "projectId":project, "resourceId":resource["resourceId"],
                "expectedRevision":resource["revision"]
            }}),
        )?;
        if checked["access"]["mode"] != "publish" {
            return Err("You no longer have permission to publish this skill.".into());
        }
        if [
            "projectId",
            "sourceId",
            "resourceId",
            "kind",
            "source",
            "logicalPath",
            "revision",
            "deleted",
            "files",
        ]
        .iter()
        .any(|field| checked["resource"][field] != resource[field])
        {
            return Err(STALE.into());
        }
    }
    Ok(resource)
}
