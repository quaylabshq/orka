//! A downloaded skill can carry code. A changed script needs approval before
//! the CLI places it in either assistant's skills directory.

use crate::{
    commands::Output,
    config::Link,
    error::{Error, Result},
    files,
    layout::{Kind, Unit},
    paths,
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::{self, IsTerminal as _, Write as _},
    path::PathBuf,
};

struct Version {
    name: String,
    id: String,
    fingerprint: String,
    scripts: Vec<String>,
}

fn version(unit: &Unit) -> Option<Version> {
    if unit.kind != Kind::Skill {
        return None;
    }
    let mut scripts = BTreeMap::new();
    for file in &unit.files {
        let relative = file.path.strip_prefix(&unit.path)?.strip_prefix('/')?;
        if script(relative, file.executable) {
            scripts.insert(relative, (&file.hash, file.executable));
        }
    }
    if scripts.is_empty() {
        return None;
    }
    let fingerprint = files::digest(json!(scripts).to_string().as_bytes());
    Some(Version {
        name: unit.title.clone(),
        id: unit.resource_id.clone().unwrap_or_default(),
        fingerprint,
        scripts: scripts.keys().map(|path| (*path).to_owned()).collect(),
    })
}

/// Scripts can be invoked through an interpreter even without an executable
/// bit. Only recognized documentation and asset formats outside script
/// directories qualify for automatic installation.
fn script(path: &str, executable: bool) -> bool {
    executable
        || path
            .split('/')
            .any(|part| part.eq_ignore_ascii_case("scripts") || part.eq_ignore_ascii_case("bin"))
        || !std::path::Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "md" | "markdown"
                        | "txt"
                        | "rst"
                        | "png"
                        | "jpg"
                        | "jpeg"
                        | "gif"
                        | "webp"
                        | "pdf"
                        | "csv"
                        | "json"
                        | "yaml"
                        | "yml"
                        | "toml"
                )
            })
}

fn marker(
    server: &str,
    account: &str,
    link: &Link,
    version: &Version,
    state: &str,
) -> Result<PathBuf> {
    let root = paths::state_root()?;
    let marker = files::digest(
        json!([
            server,
            account,
            link.project_id,
            version.id,
            version.fingerprint,
            state,
        ])
        .to_string()
        .as_bytes(),
    );
    Ok(root.join("skill-approvals").join(marker))
}

fn approved(path: &std::path::Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file() && metadata.len() == 3)
        && std::fs::read(path).is_ok_and(|bytes| bytes == b"yes")
}

fn save(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    let home = paths::home()?;
    let directory = path.parent().ok_or("Missing approvals folder.")?;
    files::safe_directory(&home, directory)?;
    paths::write_private(path, bytes)
}

// Checks and claims the prompt in one step even when two checkouts pull the
// same skill at once. Losing the claim only suppresses the prompt.
fn first_prompt(marker: &std::path::Path) -> Result<bool> {
    let folder = marker.parent().ok_or("Missing approvals folder.")?;
    files::safe_directory(&paths::home()?, folder)?;
    paths::private_dir(folder)?;
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(marker)
    {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(Error::failed(format!(
            "Couldn't record the script prompt: {error}"
        ))),
    }
}

pub fn terminal(json: bool) -> bool {
    !json && io::stdin().is_terminal() && io::stdout().is_terminal() && io::stderr().is_terminal()
}

fn confirm(version: &Version) -> Result<bool> {
    let mut stderr = io::stderr().lock();
    writeln!(
        stderr,
        "Approve scripts in skill “{}” on this machine?",
        super::printable(&version.name)
    )
    .and_then(|()| {
        for path in &version.scripts {
            writeln!(stderr, "  {}", super::printable(path))?;
        }
        write!(stderr, "[y/N] ")?;
        stderr.flush()
    })
    .map_err(|_| Error::failed("Couldn't show the script approval prompt."))?;
    let mut answer = String::new();
    io::stdin()
        .read_line(&mut answer)
        .map_err(|_| Error::failed("Couldn't read script approval."))?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

#[derive(Default)]
pub struct Held {
    versions: BTreeMap<String, Version>,
}

impl Held {
    pub fn contains(&self, unit: &Unit) -> bool {
        unit.kind == Kind::Skill && self.versions.contains_key(&unit.title)
    }

    pub fn kept_path(&self, path: &str) -> bool {
        self.versions.keys().any(|name| {
            crate::layout::SKILL_FOLDERS.iter().any(|folder| {
                let skill = format!("{folder}/{name}");
                path == skill || path.starts_with(&format!("{skill}/"))
            })
        })
    }

    pub fn append_to(&self, output: &mut Output) {
        let mut entries = Vec::new();
        for version in self.versions.values() {
            let next = uuid::Uuid::parse_str(&version.id).map(|id| {
                format!("Ask the user to run `thencee approve {id}` in their own terminal in this checkout.")
            }).unwrap_or_else(|_| "This skill has no valid resource ID. Ask the project owner to share it again.".to_owned());
            output.text.push_str(&format!(
                "Held skill “{}”. {next}\n",
                super::printable(&version.name)
            ));
            entries.push(json!({"title":version.name,"resourceId":version.id,"scripts":version.scripts,"next":next}));
        }
        output.json["held"] = json!(entries);
    }
}

pub fn hold(server: &str, account: &str, link: &Link, units: &[Unit], json: bool) -> Result<Held> {
    let mut held = Held::default();
    for unit in units {
        if held.contains(unit) {
            continue;
        }
        let Some(version) = version(unit) else {
            continue;
        };
        if approved(&marker(server, account, link, &version, "approved")?) {
            continue;
        }
        if terminal(json) && uuid::Uuid::parse_str(&version.id).is_ok() {
            let asked = marker(server, account, link, &version, "asked")?;
            if first_prompt(&asked)? && confirm(&version)? {
                save(
                    &marker(server, account, link, &version, "approved")?,
                    b"yes",
                )?;
                continue;
            }
        }
        held.versions.insert(version.name.clone(), version);
    }
    Ok(held)
}

pub fn approve(
    server: &str,
    account: &str,
    link: &Link,
    units: &[Unit],
    skill: &str,
) -> Result<Output> {
    let unit = units
        .iter()
        .find(|unit| {
            unit.kind == Kind::Skill
                && (unit.title == skill || unit.resource_id.as_deref() == Some(skill))
        })
        .ok_or("Couldn't find that shared skill for this checkout.")?;
    let Some(version) = version(unit) else {
        return Err(Error::failed(
            "This skill has no scripts that need approval.",
        ));
    };
    if uuid::Uuid::parse_str(&version.id).is_err() {
        return Err(Error::failed(
            "This skill doesn't have a valid resource ID.",
        ));
    }
    let path = marker(server, account, link, &version, "approved")?;
    let approved = if approved(&path) || confirm(&version)? {
        save(&path, b"yes")?;
        true
    } else {
        false
    };
    let message = if approved {
        "Approved this version of the scripts. Run `thencee pull` or `thencee sync` to install the skill.\n"
    } else {
        "The scripts are still held.\n"
    };
    Ok(Output::new(
        message,
        json!({"id":version.id,"approved":approved}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Target;

    #[test]
    fn approval_tracks_scripts_across_both_skill_copies_and_ignores_prose() {
        let unit = |path: &str, docs: &str, script: &str| Unit {
            kind: Kind::Skill,
            resource_id: Some("id".into()),
            title: "skill".into(),
            path: path.into(),
            folder: true,
            review: false,
            files: vec![
                Target {
                    path: format!("{path}/SKILL.md"),
                    hash: docs.into(),
                    executable: false,
                },
                Target {
                    path: format!("{path}/test.py"),
                    hash: script.into(),
                    executable: false,
                },
            ],
        };
        let before = version(&unit(".agents/skills/skill", "before", "script")).unwrap();
        let prose = version(&unit(".claude/skills/skill", "after", "script")).unwrap();
        let changed = version(&unit(".claude/skills/skill", "after", "different script")).unwrap();
        assert_eq!(before.scripts, ["test.py"]);
        assert_eq!(before.fingerprint, prose.fingerprint);
        assert_ne!(before.fingerprint, changed.fingerprint);
        assert!(script("scripts/readme.md", false));
        assert!(script("command.txt", true));
        assert!(!script("SKILL.md", false));
    }
}
