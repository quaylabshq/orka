//! Review the shared installation before intentionally retiring its Git copies.
//! Automatic moves leave an unstaged diff. An explicit move stages the deletion.

use super::{
    current_checkout, daemon::checkout_matches, engine, one_line, projects, pull, Output, Signed,
};
use crate::{
    apply, approvals, config, desktop, error::Result, files, global_skills, layout, paths, snapshot,
};
use chrono::Utc;
use orka_sync::skill_move;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};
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
    if !can_write(grant, project) {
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
    let snapshot = snapshot::fetch(&signed.api, project, signed.saved_session())?;
    let resource = published_skill(&link, row, skill, &snapshot.resources)?;
    if confirm.is_some() && !can_publish(&signed, resource)? {
        return Err("You no longer have permission to publish this skill.".into());
    }
    let store = global_skills::Store::open(&signed.api.server, account, project)?;
    let global = installed(&store, &signed.api.server, account, project, resource)?;
    let review = skill_move::review(&root, &global, skill, &resource["files"])?;
    check_checkout(&root, &link, &signed, row, &live)?;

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

fn can_write(grant: &Value, project: &str) -> bool {
    grant["write"] == true
        && grant["projectIds"]
            .as_array()
            .is_some_and(|ids| ids.iter().any(|id| id == project))
        && (grant["kinds"].is_null()
            || grant["kinds"]
                .as_array()
                .is_some_and(|kinds| kinds.iter().any(|kind| kind == "skill")))
}

fn installed(
    store: &global_skills::Store,
    server: &str,
    account: &str,
    project: &str,
    resource: &Value,
) -> Result<PathBuf> {
    let unit = layout::skill_unit(resource)?;
    if approvals::hold(server, account, project, std::slice::from_ref(&unit), true)?.contains(&unit)
    {
        return Err(
            "Review this skill's scripts with thencee approve and pull it before moving it.".into(),
        );
    }
    store.installed_skill(&unit, server, account)
}

fn check_checkout(
    root: &Path,
    link: &config::Link,
    signed: &Signed,
    row: &Value,
    live: &Value,
) -> Result<()> {
    desktop::refuse_writes()?;
    if config::link_for(root)?.as_ref() != Some(link) || !checkout_matches(link, root, row) {
        return Err("This checkout no longer matches its link. Run thencee link again.".into());
    }
    if let Some(saved) = signed.saved_session() {
        if !saved.matches_confirmation(live)
            || !config::load()?
                .session
                .as_ref()
                .is_some_and(|current| current.same_sign_in(saved))
        {
            return Err("The current sign-in changed. Review the skill again.".into());
        }
    }

    Ok(())
}

fn published_skill<'a>(
    link: &config::Link,
    row: &Value,
    skill: &str,
    resources: &'a [Value],
) -> Result<&'a Value> {
    let project = link.project_id.as_str();
    let source = json!(link.source_id);
    let mut matches = resources.iter().filter(|item| {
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
    Ok(resource)
}

fn can_publish(signed: &Signed, resource: &Value) -> Result<bool> {
    // The selected item may have changed while paging through the feed.
    let checked = signed.api.post(
        "/v2/governance/action",
        &json!({"action":"installation", "input":{
            "projectId":resource["projectId"], "resourceId":resource["resourceId"],
            "expectedRevision":resource["revision"]
        }}),
    )?;
    if checked["access"]["mode"] != "publish" {
        return Ok(false);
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
    Ok(true)
}

// The caller holds the checkout and project feed locks and has saved the
// successful global install. Never wait for the service under the skills lock.
pub(super) struct Automatic<'a> {
    pub root: &'a Path,
    pub link: &'a config::Link,
    pub signed: &'a Signed,
    pub account: &'a str,
}

#[derive(Default)]
pub(super) struct Moves {
    names: Vec<String>,
    warning: Option<&'static str>,
}

pub(super) fn moved_names(report: &Value) -> Vec<&str> {
    report["movedToGlobal"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|name| {
            !name.starts_with('.')
                && !name.contains('/')
                && orka_core::paths::safe_relative(name).is_ok()
        })
        .collect()
}

pub(super) fn recovery_needed(report: &Value) -> bool {
    ["errors", "warnings"].iter().any(|&key| {
        report[key].as_array().is_some_and(|entries| {
            entries
                .iter()
                .any(|entry| entry == skill_move::RECOVERY_NEEDED)
        })
    })
}

pub(super) fn summary(report: &Value) -> String {
    let recovery = recovery_needed(report);
    let mut text = String::new();
    if recovery {
        text.push_str(skill_move::RECOVERY_NEEDED);
        text.push('\n');
    }
    let names = moved_names(report);
    if !names.is_empty() {
        let list = names
            .into_iter()
            .map(one_line)
            .collect::<Vec<_>>()
            .join(", ");
        text.push_str(&format!("Moved to global: {list}."));
        if !recovery {
            text.push_str(
                " Review the unstaged removals with git diff and commit them for your team.",
            );
        }
        text.push('\n');
    }
    text
}

impl Moves {
    pub fn includes(&self, path: &str) -> bool {
        self.names.iter().any(|name| {
            layout::SKILL_FOLDERS
                .iter()
                .any(|base| path == format!("{base}/{name}/"))
        })
    }

    pub fn append_to(self, output: &mut Output) {
        if !self.names.is_empty() {
            output.json["movedToGlobal"] = json!(self.names);
        }
        if let Some(warning) = self.warning {
            if warning != skill_move::RECOVERY_NEEDED {
                output.text.push_str(&format!("Note: {warning}\n"));
            }
            match output.json["warnings"].as_array_mut() {
                Some(list) => list.push(json!(warning)),
                None => output.json["warnings"] = json!([warning]),
            }
        }
        output.text.push_str(&summary(&output.json));
    }
}

impl Automatic<'_> {
    pub fn run<'a>(
        &self,
        candidates: impl Iterator<Item = &'a Value>,
        feed: Option<&[Value]>,
        before_apply: impl Fn() -> Result<()>,
    ) -> Moves {
        let mut moved = Vec::new();
        let result = self.migrate(candidates, feed, before_apply, &mut moved);
        Moves {
            names: moved,
            warning: result.err().map(|error| {
                if error.message == skill_move::RECOVERY_NEEDED {
                    skill_move::RECOVERY_NEEDED
                } else {
                    "Couldn't finish moving tracked skills to global. Run thencee pull to retry."
                }
            }),
        }
    }

    fn migrate<'a>(
        &self,
        candidates: impl Iterator<Item = &'a Value>,
        feed: Option<&[Value]>,
        before_apply: impl Fn() -> Result<()>,
        moved: &mut Vec<String>,
    ) -> Result<()> {
        let Self {
            root,
            link,
            signed,
            account,
        } = *self;
        let server = &signed.api.server;
        let project = &link.project_id;
        let mut pending = candidates
            .filter_map(|item| {
                let name = item["logicalPath"].as_str()?;
                skill_move::pending(root, name).then_some((name, item))
            })
            .peekable();
        if pending.peek().is_none()
            || link.account_id.as_deref() != Some(account)
            || link.checkout_binding.is_none()
            || engine::has_claim(root)?
        {
            return Ok(());
        }
        pull::check_link(link, signed, account)?;
        let store = global_skills::Store::open(server, account, project)?;
        let mut reviews = Vec::new();
        for (name, item) in pending {
            let Ok(global) = installed(&store, server, account, project, item) else {
                continue;
            };
            if let Ok(review) = skill_move::review(root, &global, name, &item["files"]) {
                reviews.push((name, item, review.fingerprint));
            }
        }
        drop(store);
        if reviews.is_empty() {
            return Ok(());
        }

        let live = signed.live_credential()?;
        if live["accountId"] != account || !can_write(&live["grant"], project) {
            return Ok(());
        }
        let catalog = projects(&signed.api)?;
        let row = catalog
            .iter()
            .find(|row| row["id"] == *project)
            .ok_or("The linked project is no longer available.")?;
        // A share needs the published resource, including its new revision.
        let snapshot;
        let resources = match feed {
            Some(resources) => resources,
            None => {
                snapshot = snapshot::fetch(&signed.api, project, signed.saved_session())?;
                &snapshot.resources
            }
        };
        // Finish all network checks before removing even the first skill.
        let mut authorized = Vec::new();
        for (name, item, fingerprint) in reviews {
            let Ok(resource) = published_skill(link, row, name, resources) else {
                continue;
            };
            if resource["resourceId"] == item["resourceId"]
                && resource["files"] == item["files"]
                && can_publish(signed, resource)?
            {
                authorized.push((name, resource, fingerprint));
            }
        }
        if authorized.is_empty() {
            return Ok(());
        }
        let store = global_skills::Store::open(server, account, project)?;
        for (name, resource, fingerprint) in authorized {
            before_apply()?;
            check_checkout(root, link, signed, row, &live)?;
            engine::check_basic_owner(root)?;
            let global = installed(&store, server, account, project, resource)?;
            if skill_move::automatic(root, &global, name, &resource["files"], &fingerprint)? {
                moved.push(name.to_owned());
            }
        }
        Ok(())
    }
}
