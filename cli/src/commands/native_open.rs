//! Explicit, app-less native session copies. Only readable turns from the
//! selected Team snapshot become historical messages in a new local session.

use super::{current_checkout, pull, Output, Signed};
use crate::{
    config::Link,
    desktop,
    error::{Error, Result},
    files, git, paths, snapshot,
};
use orka_sync::{compact_session, native_session, session_redaction::SessionRedactor};
use serde_json::{json, Value};
use std::{
    io::Write,
    path::{Component, Path, PathBuf},
};
use uuid::Uuid;

#[derive(Clone, Copy)]
enum Provider {
    Codex,
    Claude,
}

impl Provider {
    fn parse(value: &str) -> Result<Self> {
        match value {
            "codex" => Ok(Self::Codex),
            "claude" => Ok(Self::Claude),
            _ => Err(Error::usage("--native needs codex or claude.")),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
        }
    }

    fn home(self, home: &Path) -> Result<PathBuf> {
        let provider_home = match self {
            Self::Codex => std::env::var_os("CODEX_HOME")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".codex")),
            Self::Claude => crate::layout::claude_home()?,
        };
        if !provider_home.is_absolute()
            || provider_home.parent().is_none()
            || provider_home
                .components()
                .any(|part| part == Component::ParentDir)
        {
            return Err(Error::usage(
                "The assistant's configured home must be an absolute folder.",
            ));
        }
        Ok(provider_home)
    }

    fn destination(self, home: &Path, root: &Path, date: &str, id: Uuid) -> Result<PathBuf> {
        match self {
            Self::Codex => {
                let directory = native_session::codex_directory(home, date)
                    .ok_or("Invalid Codex copy date.")?;
                Ok(directory.join(format!("rollout-{date}-{id}.jsonl")))
            }
            Self::Claude => {
                Ok(native_session::claude_directory(home, root).join(format!("{id}.jsonl")))
            }
        }
    }

    fn resume(self, id: Uuid) -> String {
        match self {
            Self::Codex => format!("codex resume {id}"),
            Self::Claude => format!("claude --resume {id}"),
        }
    }
}

pub fn open(
    session: &str,
    project: Option<&str>,
    link: Option<&Link>,
    provider: &str,
) -> Result<Output> {
    let provider = Provider::parse(provider)?;
    desktop::refuse_writes()?;
    let root = current_checkout()?;
    let checkout = git::checkout_fingerprint(&root)?;
    let mut signed = Signed::load(link.map(|link| link.server.as_str()))?;
    let project = project
        .or_else(|| link.map(|link| link.project_id.as_str()))
        .ok_or("Pass --project <id> or run from a linked Git checkout.")?;
    if Uuid::parse_str(project).is_err() {
        return Err(Error::usage("Choose a valid project ID."));
    }
    let account_before = signed.account.clone();
    let live = signed.refresh()?;
    let account = live["accountId"]
        .as_str()
        .filter(|id| Uuid::parse_str(id).is_ok())
        .ok_or("The service did not identify this sign-in's account.")?;
    if account_before
        .as_deref()
        .is_some_and(|expected| expected != account)
    {
        return Err(Error::sign_in(
            "The service returned a different account for this sign-in.",
        ));
    }
    if let Some(link) = link {
        pull::check_link(link, &signed, account)?;
    }
    let grant = &live["grant"];
    let includes = |key: &str, value: &str| {
        grant[key]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item == value))
    };
    if !includes("projectIds", project) || !includes("kinds", "session") {
        return Err(Error::failed(
            "This thencee sign-in does not grant Team sessions in that project.",
        ));
    }

    let snapshots = snapshot::fetch(&signed.api, project, signed.saved_session())?;
    let resource = snapshots
        .get(session)
        .filter(|resource| {
            resource["projectId"] == project
                && resource["kind"] == "session"
                && resource["deleted"] == false
                && resource["access"]["mode"] != "hidden"
        })
        .ok_or("The Team session is unavailable to this sign-in.")?;
    if resource["sessionFormat"] != compact_session::FORMAT {
        return Err(Error::failed("This is an older Team session format. Open it as a Markdown handoff or ask its author to share a compact copy."));
    }
    let Some([file]) = resource["files"].as_array().map(Vec::as_slice) else {
        return Err(Error::failed(
            "The compact Team session has an invalid manifest.",
        ));
    };
    let hash = file["hash"].as_str().filter(|value| {
        value.len() == 64
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    });
    let size = file["size"]
        .as_u64()
        .filter(|size| *size > 0 && *size <= compact_session::LIMIT as u64);
    let (Some(hash), Some(size)) = (hash, size) else {
        return Err(Error::failed(
            "The compact Team session has an invalid digest or size.",
        ));
    };
    if file["path"] != compact_session::PATH
        || file["executable"] != false
        || !matches!(
            resource["source"].as_str(),
            Some("codex" | "claude" | "pi" | "opencode" | "antigravity")
        )
    {
        return Err(Error::failed(
            "The compact Team session has an invalid manifest.",
        ));
    }
    let bytes = signed
        .api
        .blob(project, hash, size)?
        .map_err(Error::failed)?;
    let compact = compact_session::decode(&bytes, &resource["source"])?;
    let turns = readable_turns(&compact)?;
    let id = Uuid::new_v4();
    let path = save(provider, &root, &checkout, id, &turns)?;
    let resume = provider.resume(id);
    Ok(Output::new(
        format!(
            "Saved a new {} session to {}.\nFrom {}, run `{resume}`.\n",
            provider.name(),
            paths::display(&path),
            paths::display(&root)
        ),
        json!({"from":"native-session","projectId":project,"sessionId":session,
            "nativeId":id.to_string(),"provider":provider.name(),"path":path,"checkout":root,"resumeCommand":resume}),
    ))
}

fn readable_turns(compact: &Value) -> Result<Vec<(&'static str, String)>> {
    let mut turns = Vec::new();
    for raw in compact["turns"]
        .as_array()
        .ok_or("Missing Team conversation.")?
    {
        let role = match raw["role"].as_str() {
            Some("user") => "user",
            Some("assistant") => "assistant",
            _ => {
                return Err(Error::failed(
                    "The Team conversation has an unsupported role.",
                ))
            }
        };
        let text = raw["text"]
            .as_str()
            .ok_or("The Team conversation has an invalid message.")?;
        if !text.trim().is_empty() {
            turns.push((role, SessionRedactor::text(text)));
        }
    }
    if turns.is_empty() {
        return Err(Error::failed(
            "The Team session has no readable conversation to copy.",
        ));
    }
    Ok(turns)
}

fn save(
    provider: Provider,
    root: &Path,
    checkout: &str,
    id: Uuid,
    turns: &[(&str, String)],
) -> Result<PathBuf> {
    // The app might have been installed or the checkout moved while the
    // transcript was loading. Do not introduce a second native writer.
    desktop::refuse_writes()?;
    if !git::checkout_fingerprint(root).is_ok_and(|identity| identity == checkout) {
        return Err(Error::failed(
            "The checkout moved while preparing the session. Try again from its current location.",
        ));
    }
    let home = paths::home()?;
    let canonical_home = paths::canonical(&home)
        .map_err(|_| Error::failed("Can't locate your home for a native copy."))?;
    let configured = provider.home(&home)?;
    let (base, provider_home) = match configured.strip_prefix(&home) {
        Ok(relative) => (canonical_home.clone(), canonical_home.join(relative)),
        Err(_) => (
            configured
                .ancestors()
                .last()
                .ok_or("Missing provider drive.")?
                .to_owned(),
            configured,
        ),
    };

    let when = chrono::Utc::now();
    let timestamp = when.to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let date = when.format("%Y-%m-%dT%H-%M-%S").to_string();
    let path = provider.destination(&provider_home, root, &date, id)?;
    let directory = path.parent().ok_or("Missing native session folder.")?;
    files::safe_directory(&base, directory)?;
    let failure = |error: std::io::Error| {
        Error::failed(format!(
            "Can't save {}: {}",
            paths::display(&path),
            paths::said(&error)
        ))
    };
    let mut file = tempfile::NamedTempFile::new_in(directory).map_err(failure)?;
    let line = |record: Value, out: &mut tempfile::NamedTempFile| {
        serde_json::to_writer(&mut *out, &record).map_err(std::io::Error::other)?;
        writeln!(out)
    };
    match provider {
        Provider::Codex => {
            line(json!({"timestamp":timestamp,"type":"session_meta","payload":{
                "id":id.to_string(),"timestamp":timestamp,"cwd":root,"originator":"codex_cli_rs",
                "cli_version":"0.0.0","source":"cli","model_provider":"openai","history_mode":"legacy"
            }}), &mut file).map_err(failure)?;
            for (role, text) in turns {
                let (kind, event) = if *role == "user" {
                    ("input_text", "user_message")
                } else {
                    ("output_text", "agent_message")
                };
                line(
                    json!({"timestamp":timestamp,"type":"response_item","payload":{
                        "type":"message","role":role,"content":[{"type":kind,"text":text}]
                    }}),
                    &mut file,
                )
                .map_err(failure)?;
                line(
                    json!({"timestamp":timestamp,"type":"event_msg","payload":{
                        "type":event,"message":text
                    }}),
                    &mut file,
                )
                .map_err(failure)?;
            }
        }
        Provider::Claude => {
            let mut parent = Value::Null;
            for (role, text) in turns {
                let message_id = Uuid::new_v4().to_string();
                let mut message = json!({"role":role,"content":[{"type":"text","text":text}]});
                if *role == "assistant" {
                    message["id"] = json!(format!("msg_{message_id}"));
                    message["type"] = json!("message");
                    message["model"] = json!("<synthetic>");
                    message["stop_reason"] = json!("end_turn");
                    message["stop_sequence"] = Value::Null;
                    message["usage"] = json!({"input_tokens":0,"output_tokens":0});
                }
                line(
                    json!({"parentUuid":parent,"isSidechain":false,"userType":"external",
                        "cwd":root,"sessionId":id.to_string(),"version":"2.0.0","gitBranch":"",
                        "type":role,"uuid":message_id,"timestamp":timestamp,"message":message
                    }),
                    &mut file,
                )
                .map_err(failure)?;
                parent = json!(message_id);
            }
        }
    }
    file.as_file().sync_all().map_err(failure)?;
    files::check_existing_directory(&base, directory)?;
    file.persist_noclobber(&path)
        .map_err(|error| failure(error.error))?;
    Ok(path)
}
