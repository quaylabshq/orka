#![cfg(debug_assertions)]

mod common;

use common::*;
use flate2::{write::GzEncoder, Compression};
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const PROJECT: &str = "6f1c2b8e-1d2a-4c3b-9e8f-0a1b2c3d4e5f";
const SESSION: &str = "08fb012d-563e-4718-80c1-93befdedc887";
const OTHER: &str = "33cb5952-341e-4cf6-8881-f1c147237072";
const SECRET: &str = "thencee_cli_DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDD";
const SPONSORED: &str = "thencee_agent_DDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDDD";
const REQUEST: &str = "Please review the parser.";
const ANSWER: &str = "The parser now accepts Unicode.";

fn service(grants_sessions: bool, legacy: bool, tampered: bool) -> Server {
    let text = json!({
        "format":"orka-transcript-v1","provider":"codex","includeToolCalls":true,
        "files":["private-path-from-source"],"turns":[
            {"role":"user","text":format!("{REQUEST}\nCredential: {SECRET}\nSponsored: {SPONSORED}")},
            {"role":"assistant","text":"","tools":[{"name":"shell","input":"private tool command","output":"private tool output"}]},
            {"role":"assistant","text":ANSWER}
        ]
    });
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(text.to_string().as_bytes()).unwrap();
    let mut blob = encoder.finish().unwrap();
    let hash = digest(&blob);
    if tampered {
        blob[5] ^= 1;
    }
    let event = |session, hash: &str| {
        json!({"resource":{
            "resourceId":session,"projectId":PROJECT,"kind":"session","source":"codex","revision":4,
            "sessionFormat":if legacy {"legacy"} else {"orka-transcript-v1"},
            "deleted":false,"access":{"mode":"read"},
            "files":[{"path":"transcript.json.gz","executable":false,"size":blob.len(),"hash":hash}]
        }})
    };
    let feed = json!({"events":[event(SESSION, &hash), event(OTHER, &"a".repeat(64))]});
    Server::start(move |request| {
        assert_eq!(request.bearer(), Some(CREDENTIAL));
        assert_eq!(request.method, "GET");
        match request.path() {
            "/v2/cli/credential" => reply(
                200,
                json!({"accountId":ACCOUNT,"grant":{
                    "projectIds":[PROJECT],"kinds":if grants_sessions {json!(["session"])} else {json!(["memory"])},
                    "personal":false,"write":false
                }}),
            ),
            "/v2/sync/pull" => {
                assert_eq!(request.query("projectId").as_deref(), Some(PROJECT));
                reply(200, feed.clone())
            }
            path if path == format!("/v2/blobs/{PROJECT}/{hash}") => bytes(&blob),
            _ => reply(404, json!({"error":"Unexpected route"})),
        }
    })
}

fn native(home: &Home, checkout: &Checkout, provider: &str) -> Run {
    home.run(
        &checkout.root,
        &[
            "open",
            SESSION,
            "--project",
            PROJECT,
            "--native",
            provider,
            "--json",
        ],
    )
}

fn imported(result: &Run) -> (PathBuf, String, Vec<Value>) {
    assert_eq!(result.code, 0, "{}{}", result.stdout, result.stderr);
    let output = result.json();
    let path = PathBuf::from(output["path"].as_str().unwrap());
    let id = output["nativeId"].as_str().unwrap().to_owned();
    assert_ne!(id, SESSION);
    uuid::Uuid::parse_str(&id).unwrap();
    let native = fs::read_to_string(&path).unwrap();
    assert!(native.contains(REQUEST) && native.contains(ANSWER));
    assert!(native.contains("[REDACTED]"));
    for omitted in [
        SECRET,
        SPONSORED,
        "private tool command",
        "private tool output",
        "private-path-from-source",
    ] {
        assert!(!native.contains(omitted));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    (
        path,
        id,
        native
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect(),
    )
}

#[test]
fn opens_only_the_named_team_session_as_fresh_codex_and_claude_history() {
    let server = service(true, false, false);
    let home = Home::new();
    home.sign_in(&server.origin, json!({"projectIds":[],"kinds":[]}));
    let checkout = Checkout::new("work", None);
    let existing = home.path.join(".codex/session_index.jsonl");
    fs::create_dir_all(existing.parent().unwrap()).unwrap();
    fs::write(&existing, b"existing index\n").unwrap();

    let codex = native(&home, &checkout, "codex");
    let (codex_path, codex_id, records) = imported(&codex);
    assert!(codex_path.starts_with(home.path.join(".codex/sessions")));
    assert_eq!(records[0]["payload"]["id"], codex_id);
    assert_eq!(records[0]["payload"]["cwd"], json!(checkout.root));
    assert_eq!(
        codex.json()["resumeCommand"],
        format!("codex resume {codex_id}")
    );

    let claude = native(&home, &checkout, "claude");
    let (claude_path, claude_id, records) = imported(&claude);
    assert!(claude_path.starts_with(home.path.join(".claude/projects")));
    assert_eq!(records.len(), 2);
    assert_eq!(records[1]["parentUuid"], records[0]["uuid"]);
    assert_eq!(records[1]["sessionId"], claude_id);
    assert_eq!(
        claude.json()["resumeCommand"],
        format!("claude --resume {claude_id}")
    );

    let (new_path, new_id, _) = imported(&native(&home, &checkout, "codex"));
    assert_ne!(new_path, codex_path);
    assert_ne!(new_id, codex_id);
    assert_eq!(fs::read(existing).unwrap(), b"existing index\n");
    assert!(!checkout.root.join(".thencee").exists());
    let blobs: Vec<_> = server
        .requests()
        .into_iter()
        .filter(|request| request.path().starts_with("/v2/blobs/"))
        .collect();
    assert_eq!(blobs.len(), 3);
    assert!(blobs.iter().all(|blob| blob.path() == blobs[0].path()));
}

#[test]
fn refuses_unauthorized_legacy_and_corrupt_snapshots_before_creating_history() {
    for (grants, legacy, tampered) in [
        (false, false, false),
        (true, true, false),
        (true, false, true),
    ] {
        let server = service(grants, legacy, tampered);
        let home = Home::new();
        home.sign_in(&server.origin, json!({}));
        let checkout = Checkout::new("work", None);
        let run = native(&home, &checkout, "codex");
        assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
        assert!(!home.path.join(".codex").exists());
        let requests = server.requests();
        assert_eq!(
            requests
                .iter()
                .filter(|request| request.path().starts_with("/v2/blobs/"))
                .count(),
            usize::from(tampered)
        );
    }
}

#[test]
fn native_options_preserve_markdown_and_the_desktops_ownership() {
    let server = service(true, false, false);
    let home = Home::new();
    home.sign_in(&server.origin, json!({}));
    let checkout = Checkout::new("work", None);
    let run = home.run(
        &checkout.root,
        &[
            "open",
            SESSION,
            "--project",
            PROJECT,
            "--out",
            "note.md",
            "--native",
            "claude",
            "--json",
        ],
    );
    assert_eq!(run.code, 2);
    assert!(!checkout.root.join("note.md").exists());
    home.install_desktop();
    assert_eq!(native(&home, &checkout, "claude").code, 4);
    assert!(server.requests().is_empty());
}

#[cfg(unix)]
#[test]
fn refuses_to_write_through_a_native_home_symlink() {
    let server = service(true, false, false);
    let home = Home::new();
    let elsewhere = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), home.path.join(".codex")).unwrap();
    home.sign_in(&server.origin, json!({}));
    let checkout = Checkout::new("work", None);
    assert_eq!(native(&home, &checkout, "codex").code, 1);
    assert!(!Path::new(elsewhere.path()).join("sessions").exists());
}
