use super::{current_checkout, now, Output, Signed};
use crate::api::Api;
use crate::apply::{self, Outcome, State};
use crate::config;
use crate::desktop;
use crate::error::{Error, Kind, Result};
use crate::files::digest;
use crate::git;
use crate::layout::{self, Target, Unit};
use crate::memory;
use crate::paths::{self, display};
use crate::snapshot;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::Path,
};

pub fn pull() -> Result<Output> {
    desktop::refuse_writes()?;
    let mut signed = Signed::load()?;
    let root = current_checkout()?;
    let link = config::link_for(&root)?.ok_or_else(|| {
        Error::failed("This checkout isn't linked to a project. Run `thencee link` first.")
    })?;
    if link.server != signed.credential.server {
        return Err(Error::failed(format!(
            "This checkout is linked on {}, but thencee is signed in to {}. Run `thencee link` again.",
            link.server, signed.credential.server
        )));
    }
    if let Some(linked) = &link.account_id {
        if signed.account()?.is_some_and(|account| &account != linked) {
            return Err(Error::failed(
                "This checkout was linked by another account. Run `thencee link` again.",
            ));
        }
    }
    let snapshot = snapshot::fetch(&signed.api, &link.project_id)?;
    let source = json!(link.source_id);
    let resources: Vec<Value> = snapshot
        .resources
        .into_iter()
        .filter(|resource| matches!(resource["kind"].as_str(), Some("memory" | "skill" | "plan")))
        .collect();
    let mut plan = layout::plan(&root, &resources, &source, snapshot.governed);

    let mut sizes = HashMap::new();
    for file in resources
        .iter()
        .flat_map(|resource| resource["files"].as_array().into_iter().flatten())
    {
        if let (Some(hash), Some(size)) = (file["hash"].as_str(), file["size"].as_u64()) {
            sizes.insert(hash.to_owned(), size);
        }
    }
    // The index lists memories by their text, so it needs every memory's
    // first file even when the memory itself was skipped.
    let catalog_hashes: BTreeSet<String> = resources
        .iter()
        .filter(|r| {
            r["kind"] == "memory"
                && r["deleted"] == false
                && r["sourceId"] == source
                && r["access"]["mode"] != "hidden"
        })
        .filter_map(|r| r["files"][0]["hash"].as_str().map(str::to_owned))
        .collect();
    let mut content = download(
        &signed.api,
        &link.project_id,
        &root,
        &plan.units,
        &catalog_hashes,
        &sizes,
    )?;
    let texts: HashMap<String, String> = catalog_hashes
        .iter()
        .filter_map(|hash| {
            let text = String::from_utf8(content.get(hash)?.clone()).ok()?;
            Some((hash.clone(), text))
        })
        .collect();
    let index = memory::index(&resources, &texts, &source, snapshot.governed).into_bytes();
    let index_hash = digest(&index);
    content.insert(index_hash.clone(), index);
    plan.units.push(Unit {
        kind: layout::Kind::Memory,
        resource_id: None,
        title: "Memory index".into(),
        path: memory::INDEX_PATH.into(),
        folder: false,
        files: vec![Target {
            path: memory::INDEX_PATH.into(),
            hash: index_hash,
            executable: false,
        }],
        review: false,
    });

    let state_path = apply::state_path(&root)?;
    let previous: State = paths::read_json(&state_path)?.unwrap_or_default();
    let tops: BTreeSet<String> = plan
        .units
        .iter()
        .map(|unit| match unit.path.strip_prefix(".thencee/") {
            Some(_) => ".thencee".to_owned(),
            None => unit.path.clone(),
        })
        .collect();
    let tracked = git::tracked(&root, &tops)?;
    let mut report = apply::apply(&root, &plan.units, &content, &previous, &tracked)?;
    report.state.root = root.to_string_lossy().into_owned();
    report.state.project_id = link.project_id.clone();
    report.state.source_id = link.source_id.clone();
    report.state.pulled_at = now();
    paths::write_json(&state_path, &report.state)?;

    // Git doesn't need to see what thencee keeps up to date: its own folder,
    // skill folders it wrote and incoming versions it staged.
    let mut excluded = BTreeSet::from([".thencee/".to_owned()]);
    for unit in plan.units.iter().filter(|unit| unit.folder) {
        let prefix = format!("{}/", unit.path);
        if report
            .state
            .files
            .keys()
            .any(|path| path.starts_with(&prefix))
        {
            excluded.insert(prefix);
        }
    }
    excluded.extend(
        report
            .state
            .staged
            .keys()
            .filter(|path| !path.starts_with(".thencee/"))
            .cloned(),
    );
    let mut warnings = Vec::new();
    let exclude_file = match git::exclude(&root, &excluded) {
        Ok(file) => Some(display(&file)),
        Err(error) => {
            warnings.push(format!(
                "Couldn't update Git's exclude file, so pulled files may show as untracked: {}",
                error.message
            ));
            None
        }
    };
    Ok(summary(
        &link,
        &root,
        snapshot.governed,
        &plan,
        &report,
        exclude_file,
        warnings,
    ))
}

/// Gets the bytes for every file to write, reusing matching local copies and
/// downloading each remaining blob once.
fn download(
    api: &Api,
    project: &str,
    root: &Path,
    units: &[Unit],
    extra: &BTreeSet<String>,
    sizes: &HashMap<String, u64>,
) -> Result<HashMap<String, Vec<u8>>> {
    let mut local: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for unit in units {
        for (file, incoming) in unit.files.iter().zip(unit.incoming_files()) {
            local
                .entry(file.hash.as_str())
                .or_default()
                .extend([file.path.clone(), incoming.path]);
        }
    }
    let mut content = HashMap::new();
    for hash in local
        .keys()
        .copied()
        .chain(extra.iter().map(String::as_str))
    {
        if content.contains_key(hash) {
            continue;
        }
        let reused = local.get(hash).into_iter().flatten().find_map(|path| {
            let path = root.join(path);
            let regular = fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_file());
            let bytes = fs::read(&path).ok().filter(|_| regular)?;
            (digest(&bytes) == hash).then_some(bytes)
        });
        let bytes = match reused {
            Some(bytes) => bytes,
            None => {
                let size = *sizes.get(hash).ok_or("A shared file has no size")?;
                api.blob(project, hash, size)?
            }
        };
        content.insert(hash.to_owned(), bytes);
    }
    Ok(content)
}

#[derive(Default)]
struct Counts {
    added: usize,
    updated: usize,
    unchanged: usize,
    staged: usize,
    failed: usize,
}

fn rank(outcome: &Outcome) -> u8 {
    match outcome {
        Outcome::Unchanged => 0,
        Outcome::Added => 1,
        Outcome::Updated => 2,
        Outcome::Staged(_) => 3,
        Outcome::Failed(_) => 4,
    }
}

fn summary(
    link: &config::Link,
    root: &Path,
    governed: bool,
    plan: &layout::Plan,
    report: &apply::Report,
    exclude_file: Option<String>,
    warnings: Vec<String>,
) -> Output {
    // One outcome per shared item: a skill's two copies count once, as the
    // copy that needs the most attention.
    let mut items: BTreeMap<(layout::Kind, String), &Outcome> = BTreeMap::new();
    let mut staged = Vec::new();
    let mut failed = Vec::new();
    for (unit, outcome) in plan.units.iter().zip(&report.outcomes) {
        if let Some(id) = &unit.resource_id {
            let entry = items.entry((unit.kind, id.clone())).or_insert(outcome);
            if rank(outcome) > rank(entry) {
                *entry = outcome;
            }
        }
        match outcome {
            Outcome::Staged(reason) => staged.push(json!({
                "title": unit.title,
                "path": unit.path,
                "incoming": unit.incoming(),
                "reason": reason.key(),
                "detail": reason.describe(),
            })),
            Outcome::Failed(reason) => {
                failed.push(json!({"title":unit.title,"path":unit.path,"reason":reason}))
            }
            _ => {}
        }
    }
    let mut counts: BTreeMap<layout::Kind, Counts> = BTreeMap::new();
    for ((kind, _), outcome) in items {
        let count = counts.entry(kind).or_default();
        match outcome {
            Outcome::Added => count.added += 1,
            Outcome::Updated => count.updated += 1,
            Outcome::Unchanged => count.unchanged += 1,
            Outcome::Staged(_) => count.staged += 1,
            Outcome::Failed(_) => count.failed += 1,
        }
    }

    let repository = link
        .source_name
        .as_deref()
        .map(|name| format!(" (repository “{name}”)"))
        .unwrap_or_default();
    let mut text = format!(
        "Pulled {}{repository} into {}.\n",
        link.project_name,
        display(root)
    );
    let mut kinds = serde_json::Map::new();
    for kind in [
        layout::Kind::Memory,
        layout::Kind::Instruction,
        layout::Kind::Skill,
        layout::Kind::Plan,
    ] {
        let count = counts.remove(&kind).unwrap_or_default();
        let parts: Vec<String> = [
            (count.added, "added"),
            (count.updated, "updated"),
            (count.unchanged, "unchanged"),
            (count.staged, "staged"),
            (count.failed, "failed"),
        ]
        .into_iter()
        .filter(|(number, _)| *number > 0)
        .map(|(number, label)| format!("{number} {label}"))
        .collect();
        text.push_str(&format!(
            "{}: {}\n",
            kind.label(),
            if parts.is_empty() {
                "none".to_owned()
            } else {
                parts.join(", ")
            }
        ));
        kinds.insert(
            kind.key().into(),
            json!({"added":count.added,"updated":count.updated,"unchanged":count.unchanged,"staged":count.staged,"failed":count.failed}),
        );
    }
    if !staged.is_empty() {
        text.push_str("Kept your version; the incoming version is next to it:\n");
        for item in &staged {
            text.push_str(&format!(
                "  {} → {} ({})\n",
                item["path"].as_str().unwrap_or_default(),
                item["incoming"].as_str().unwrap_or_default(),
                item["detail"].as_str().unwrap_or_default()
            ));
        }
    }
    if !report.removed.is_empty() {
        text.push_str(&format!(
            "Removed {} file{} no longer shared.\n",
            report.removed.len(),
            if report.removed.len() == 1 { "" } else { "s" }
        ));
    }
    if !report.kept.is_empty() {
        text.push_str("Kept files that are no longer shared because you changed them:\n");
        for path in &report.kept {
            text.push_str(&format!("  {path}\n"));
        }
    }
    if !plan.skipped.is_empty() {
        text.push_str("Skipped:\n");
        for skipped in &plan.skipped {
            text.push_str(&format!("  {}: {}\n", skipped.title, skipped.reason));
        }
    }
    if !failed.is_empty() {
        text.push_str("Couldn't write:\n");
        for item in &failed {
            text.push_str(&format!(
                "  {}: {}\n",
                item["path"].as_str().unwrap_or_default(),
                item["reason"].as_str().unwrap_or_default()
            ));
        }
    }
    for warning in &warnings {
        text.push_str(&format!("Note: {warning}\n"));
    }
    let skipped: Vec<Value> = plan
        .skipped
        .iter()
        .map(|item| json!({"resourceId":item.resource_id,"title":item.title,"reason":item.reason}))
        .collect();
    let output = Output::new(
        text,
        json!({
            "project": {"id": link.project_id, "name": link.project_name},
            "sourceId": link.source_id,
            "root": display(root),
            "governed": governed,
            "kinds": kinds,
            "staged": staged,
            "removed": report.removed,
            "kept": report.kept,
            "skipped": skipped,
            "failed": failed,
            "excludeFile": exclude_file,
            "warnings": warnings,
        }),
    );
    if failed.is_empty() {
        output
    } else {
        output.with_code(Kind::Failed)
    }
}
