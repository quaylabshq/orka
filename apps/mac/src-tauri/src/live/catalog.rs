//! A fresh, room-scoped list of names. Reading file contents still goes through
//! the owner's evidence review. Never reuse one workspace's list for another.
use super::{transcript, Result, Runtime};
use orka_core::paths;
use serde_json::{json, Value};
use std::path::Path;

const MAX_BYTES: usize = 400 * 1024;
const MAX_FILES: usize = 5000;
const UNAVAILABLE: &str = "Project unavailable for suggestions.";

fn visible(part: &str) -> bool {
    let lower = part.to_ascii_lowercase();
    !part.starts_with('.')
        && !part.contains([':', '\\'])
        && !part.chars().any(|c| {
            c.is_control() || matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        && !matches!(
            lower.as_str(),
            "node_modules"
                | "target"
                | "dist"
                | "build"
                | "coverage"
                | "__pycache__"
                | "venv"
                | "vendor"
                | "private"
                | "config.json"
                | "config.toml"
                | "settings.json"
                | "mcp.json"
                | "auth.json"
                | "tokens.json"
                | "token.json"
                | "authorized_keys"
                | "oauth.json"
                | "service-account.json"
                | "cookies.txt"
        )
        && ![
            "credential",
            "secret",
            "password",
            ".env.",
            "private_key",
            "private-key",
            "id_rsa",
            "id_ed25519",
            "id_dsa",
            "id_ecdsa",
        ]
        .iter()
        .any(|term| lower.contains(term))
        && ![
            ".pem",
            ".p12",
            ".pfx",
            ".key",
            ".keystore",
            ".env",
            ".kdbx",
            ".keychain",
            ".sqlite",
            ".log",
        ]
        .iter()
        .any(|suffix| lower.ends_with(suffix))
}

pub(super) fn project_files(root: &Path) -> Result<Vec<String>> {
    if !root.is_dir()
        || root.parent().is_none()
        || root.canonicalize().as_deref().ok() != Some(root)
    {
        return Err(UNAVAILABLE.into());
    }
    let walker = ignore::WalkBuilder::new(root)
        .follow_links(false)
        .require_git(false)
        .max_depth(Some(64))
        .sort_by_file_name(|a, b| a.cmp(b))
        .filter_entry(|entry| {
            entry.depth() == 0
                || (!entry.path_is_symlink() && entry.file_name().to_str().is_some_and(visible))
        })
        .build();
    let mut files = Vec::new();
    for entry in walker.take(50_000).flatten() {
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let Ok(path) = entry.path().strip_prefix(root) else {
            continue;
        };
        let Ok(name) = paths::portable_relative(path) else {
            continue;
        };
        if name.len() <= 256 && !paths::is_os_metadata(&name) && transcript::redact(&name) == name {
            files.push(name);
            if files.len() >= MAX_FILES {
                break;
            }
        }
    }
    Ok(files)
}

// Reserve room for file suggestions even when every tool has a long description.
fn bounded(skills: Vec<Value>, connectors: Vec<Value>, files: Vec<String>) -> Value {
    let mut budget = MAX_BYTES - 64;
    let mut descriptions = 96 * 1024;
    let mut fit = |mut values: Vec<Value>| {
        values.retain_mut(|item| {
            if let Some(fields) = item.as_object_mut() {
                if let Some(description) = fields.get("description") {
                    let cost = description.to_string().len() + 16;
                    if cost <= descriptions {
                        descriptions -= cost;
                    } else {
                        fields.remove("description");
                    }
                }
            }
            let cost = item.to_string().len() + 1;
            if cost > budget {
                return false;
            }
            budget -= cost;
            true
        });
        values
    };
    let skills = fit(skills);
    let connectors = fit(connectors);
    let files = files
        .into_iter()
        .filter(|name| {
            let cost = json!(name).to_string().len() + 1;
            if cost > budget {
                return false;
            }
            budget -= cost;
            true
        })
        .collect::<Vec<_>>();
    json!({"skills":skills, "connectors":connectors, "files":files})
}

pub(super) fn with_files(
    root: &Path,
    runtime: Option<&Runtime>,
    files: Vec<String>,
) -> Result<Value> {
    let (skills, connectors) = runtime
        .map(|r| r.catalog_entries(root))
        .transpose()?
        .unwrap_or_default();
    Ok(bounded(skills, connectors, files))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn indexed_names_follow_ignore_rules_and_removals_without_a_repository() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir_all(root.join("src")).unwrap();
        fs::create_dir_all(root.join("private")).unwrap();
        fs::write(root.join(".gitignore"), "ignored.txt\n").unwrap();
        for path in [
            "src/hello.rs",
            "ignored.txt",
            ".env",
            "production.env",
            "private/data.txt",
            "secret.env.local",
            "passwords.txt",
            "settings.json",
            "id_rsa",
            "client.key",
            "a:b.txt",
            "config.toml",
            "hidden.pem",
            "sample.pfx",
        ] {
            fs::write(root.join(path), "body is private").unwrap();
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("private"), root.join("alias")).unwrap();
            std::os::unix::fs::symlink(root.join(".env"), root.join("config.txt")).unwrap();
        }
        let view = with_files(&root, None, project_files(&root).unwrap()).unwrap();
        assert_eq!(
            view,
            json!({"skills":[],"connectors":[],"files":["src/hello.rs"]})
        );
        fs::remove_file(root.join("src/hello.rs")).unwrap();
        fs::write(root.join("README.md"), "updated").unwrap();
        assert_eq!(project_files(&root).unwrap(), vec!["README.md"]);
    }

    #[test]
    fn long_encoded_strings_cannot_exceed_the_wire_budget() {
        let entries = (0..512)
            .map(|i| json!({"name":i.to_string(),"description":"界".repeat(160)}))
            .collect::<Vec<_>>();
        let files = (0..5000)
            .map(|i| format!("{}-{i}", "a".repeat(250)))
            .collect();
        let data = bounded(entries.clone(), entries, files);
        assert!(data.to_string().len() <= MAX_BYTES);
        assert_eq!(data["connectors"].as_array().unwrap().len(), 512);
        assert!(!data["files"].as_array().unwrap().is_empty());
    }
}
