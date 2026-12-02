use super::{clamp_title, slugify, Redactor, PAYLOAD_LIMIT};
use crate::{
    db::{self, Result},
    indexer, packages, projects,
    session_redaction::SessionRedactor,
};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

const MAX_SKILLS: usize = 50;
const MAX_FILES: usize = 200;
const MAX_FILE_BYTES: usize = 1_000_000;
const SKILL_GUIDE: &str = "SKILL.md";
pub(super) const REVIEW_CHANGED: &str =
    "The session or a selected memory or skill changed. Reopen the handoff to review it again.";
const TOO_LARGE: &str =
    "The selected skills are too large to send. Choose fewer skills and try again. Nothing was shared.";

pub(super) type Selection = BTreeMap<String, String>;

pub(super) fn selection(input: &Value) -> Result<Selection> {
    if input.is_null() {
        return Ok(Selection::new());
    }
    let selected: Selection =
        serde_json::from_value(input.clone()).map_err(|_| "Invalid skill selection")?;
    if selected.len() > MAX_SKILLS {
        return Err(format!("Choose up to {MAX_SKILLS} skills per handoff."));
    }
    Ok(selected)
}

struct Skill {
    id: String,
    title: String,
    slug: String,
    scope: &'static str,
    files: Vec<Value>,
}

impl Skill {
    fn from_resource(resource: Value, scope: &'static str) -> Option<Self> {
        if resource["deleted"] == true || resource["access"]["mode"] == "hidden" {
            return None;
        }
        let id = resource["resourceId"].as_str()?.to_owned();
        let name = resource["logicalPath"].as_str()?.rsplit('/').next()?;
        let title = resource["title"]
            .as_str()
            .filter(|title| !title.trim().is_empty())
            .unwrap_or(name)
            .to_owned();
        let mut slug = slugify(&SessionRedactor::text(name), "skill");
        let scrubbed = SessionRedactor::text(&slug);
        if scrubbed != slug {
            slug = slugify(&scrubbed, "skill");
        }
        let files = resource["files"].as_array()?;
        if files.len() > MAX_FILES || !files.iter().all(valid_file) {
            return None;
        }
        let guide = files.iter().find(|file| file["path"] == SKILL_GUIDE)?;
        let guide = db::blob_read(guide["hash"].as_str()?).ok()?;
        if text(&guide)?.trim().is_empty() {
            return None;
        }
        Some(Self {
            id,
            title,
            slug,
            scope,
            files: files.clone(),
        })
    }

    fn version(&self) -> String {
        // Bind paths, hashes and presentation fields to the version shown during review.
        db::digest(
            json!([self.files, self.title, self.slug, self.scope])
                .to_string()
                .as_bytes(),
        )
    }
}

fn valid_file(file: &Value) -> bool {
    let Some(path) = file["path"].as_str() else {
        return false;
    };
    packages::safe_relative(path).is_ok()
        && !packages::is_env_path(path)
        && SessionRedactor::text(path) == path
        && file["size"]
            .as_u64()
            .is_some_and(|size| size <= MAX_FILE_BYTES as u64)
        && file["hash"].is_string()
}

fn text(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    text.chars()
        .all(|ch| !ch.is_control() || matches!(ch, '\t' | '\n' | '\r'))
        .then_some(text)
}

fn project_skills(db: &Connection, project: &Value) -> Result<Vec<Skill>> {
    let project_id = project["id"].as_str().ok_or("Missing project")?;
    let local = {
        // Refresh local files for review and submission; the catalog scan does
        // not queue publication or choose between conflicting local mirrors.
        let _lock = projects::lock()?;
        indexer::discover(db, project, "skill")?
    };
    let shared = db::rows(
        db,
        "SELECT value FROM resources WHERE project=? AND json_extract(value,'$.kind')='skill' ORDER BY id",
        &[&project_id],
    )?;
    let by_id: BTreeMap<_, _> = shared
        .iter()
        .filter_map(|resource| Some((resource["resourceId"].as_str()?, resource)))
        .collect();
    let mut seen = HashSet::new();
    let mut skills = Vec::new();
    for entry in local {
        let resource = &entry["resource"];
        let Some(id) = resource["resourceId"].as_str() else {
            continue;
        };
        if let Some(known) = by_id.get(id) {
            if known["access"]["mode"] == "hidden" || known["deleted"] == true {
                continue;
            }
            if known["files"] == resource["files"] {
                continue;
            }
        }
        if let Some(skill) = Skill::from_resource(resource.clone(), "local") {
            seen.insert(skill.id.clone());
            skills.push(skill);
        }
    }
    for resource in shared {
        if resource["resourceId"]
            .as_str()
            .is_some_and(|id| seen.contains(id))
        {
            continue;
        }
        if let Some(skill) = Skill::from_resource(resource, "shared") {
            skills.push(skill);
        }
    }
    skills.sort_by(|a, b| (&a.title, &a.id).cmp(&(&b.title, &b.id)));
    Ok(skills)
}

pub(super) fn candidates(db: &Connection, project: &Value) -> Result<Vec<Value>> {
    Ok(project_skills(db, project)?
        .into_iter()
        .map(|skill| {
            json!({
                "id": skill.id,
                "version": skill.version(),
                "title": clamp_title(&SessionRedactor::text(&skill.title)),
                "scope": skill.scope,
            })
        })
        .collect())
}

pub(super) fn prepare(
    db: &Connection,
    project: &Value,
    selected: &Selection,
    redactor: &mut Redactor,
) -> Result<Vec<Value>> {
    if selected.is_empty() {
        return Ok(Vec::new());
    }
    let mut skills = Vec::new();
    let mut bytes = 0;
    for skill in project_skills(db, project)? {
        let Some(version) = selected.get(&skill.id) else {
            continue;
        };
        if skill.version() != *version {
            return Err(REVIEW_CHANGED.into());
        }
        let mut files = Vec::new();
        for file in skill.files {
            let path = file["path"].as_str().ok_or(REVIEW_CHANGED)?;
            let hash = file["hash"].as_str().ok_or(REVIEW_CHANGED)?;
            let raw = db::blob_read(hash).map_err(|_| REVIEW_CHANGED)?;
            let Some(content) = text(&raw) else { continue };
            let content = redactor.text(content);
            bytes += content.len();
            if content.len() > MAX_FILE_BYTES || bytes > PAYLOAD_LIMIT {
                return Err(TOO_LARGE.into());
            }
            files.push(json!({"path": path, "content": content}));
        }
        skills.push(json!({
            "slug": skill.slug,
            "title": clamp_title(&redactor.text(&skill.title)),
            "files": files,
        }));
    }
    if skills.len() != selected.len() {
        return Err(REVIEW_CHANGED.into());
    }
    Ok(skills)
}
