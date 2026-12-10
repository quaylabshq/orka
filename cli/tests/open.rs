//! Opening browser handoffs and team sessions as Markdown, against a fake
//! service and a fake Dashboard.

// Release builds ignore THENCEE_TEST_HOME, so these tests would use your
// real ~/.thencee and keychain. They build only without --release.
#![cfg(debug_assertions)]

mod common;

use common::*;
use serde_json::{json, Value};
use std::fs;

const PROJECT: &str = "6f1c2b8e-1d2a-4c3b-9e8f-0a1b2c3d4e5f";
const SESSION: &str = "0d6f3a2b-7c1e-4f5a-9b8c-1d2e3f4a5b6c";
const HANDOFF: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";
const MARKDOWN: &str = "# Continue Team in Claude Code\n\nPrepared now.\n";
const STARTER: &str = "Continue the Team work using the attached Orka handoff.";
const PROMPT: &str = "# Orka handoff: Fix the sync bug\n\nDownload and extract the ZIP.\n";

fn handoff(filename: &str) -> Value {
    json!({
        "filename": filename,
        "markdown": MARKDOWN,
        "sources": [{"id":SESSION,"projectId":PROJECT,"title":"Fix the sync bug","kind":"session","revision":3,"truncated":false,"excerptPosition":"end"}],
        "starterPrompt": STARTER,
    })
}

/// A service whose session route answers with `answer`.
fn service(answer: impl Fn(&Request) -> Response + Send + Sync + 'static) -> Server {
    Server::start(
        move |request| match (request.method.as_str(), request.path()) {
            ("POST", "/v2/cli/handoff") => answer(request),
            _ => reply(404, json!({"error":"Not found"})),
        },
    )
}

fn markdown(body: &str) -> Response {
    bytes(body.as_bytes())
        .header("Content-Type", "text/markdown; charset=utf-8")
        .header(
            "Content-Disposition",
            "attachment; filename=\"fix-the-sync-bug.md\"",
        )
}

/// A Dashboard that hands out one browser handoff.
fn dashboard() -> Server {
    Server::start(|request| {
        if request.method == "GET" && request.path() == format!("/handoff/{HANDOFF}/download") {
            markdown(PROMPT)
        } else {
            reply(
                404,
                json!({"error":"This handoff link is unavailable, expired, or was revoked."}),
            )
        }
    })
}

/// Links `checkout` to the project on `server`, as `thencee link` would.
fn link(home: &Home, checkout: &Checkout, server: &str) {
    fs::create_dir_all(home.path.join(".thencee")).unwrap();
    fs::write(
        home.state("links.json"),
        json!({"links":[{"root":checkout.root,"server":server,"accountId":ACCOUNT,"projectId":PROJECT,"projectName":"Team","linkedAt":"2026-12-09T00:00:00Z"}]})
            .to_string(),
    )
    .unwrap();
}

fn saved(checkout: &Checkout, name: &str) -> std::path::PathBuf {
    checkout.root.join(".thencee").join("handoffs").join(name)
}

#[test]
fn saves_a_session_in_the_linked_checkout() {
    let server = service(|_| reply(200, handoff(&format!("orka-handoff-{PROJECT}.md"))));
    let home = Home::new();
    home.sign_in(&server.origin, json!({"write":false}));
    let checkout = Checkout::new("app", None);
    link(&home, &checkout, &server.origin);
    let folder = checkout.root.join("src");
    fs::create_dir_all(&folder).unwrap();

    let run = home.run(&folder, &["open", SESSION]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    let path = saved(&checkout, &format!("orka-handoff-{PROJECT}.md"));
    assert_eq!(fs::read_to_string(&path).unwrap(), MARKDOWN);
    assert!(run.stdout.starts_with(&format!(
        "Saved the handoff for \"Fix the sync bug\" to {}.\n",
        path.display()
    )));
    // The starter prompt comes last, to paste.
    assert!(
        run.stdout.ends_with(&format!("\n\n{STARTER}\n")),
        "{}",
        run.stdout
    );
    let sent = server.find("POST", "/v2/cli/handoff");
    assert_eq!(
        sent[0].json(),
        json!({"projectId":PROJECT,"sessionId":SESSION})
    );
    assert_eq!(sent[0].bearer(), Some(CREDENTIAL));
    // Git doesn't see it.
    assert_eq!(checkout.read(".thencee/.gitignore"), "*\n");
    assert_eq!(git(&checkout.root, &["status", "--porcelain"]), "");
    run.shows_no_secret();

    // A second open of the project's sessions doesn't replace the file.
    fs::write(&path, "mine").unwrap();
    let run = home.run(&checkout.root, &["open", SESSION, "--json"]);
    assert_eq!(run.code, 1);
    run.fails_with("failed", &format!("{} already exists.", path.display()));
    assert_eq!(fs::read_to_string(&path).unwrap(), "mine");

    // --out names the file, which it may replace.
    let out = checkout.root.join("handoff.md");
    fs::write(&out, "old").unwrap();
    let run = home.run(
        &checkout.root,
        &["open", SESSION, "--out", "handoff.md", "--json"],
    );
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    let output = run.json();
    assert_eq!(output["path"], out.to_str().unwrap());
    assert_eq!(output["starterPrompt"], STARTER);
    assert_eq!(output["projectId"], PROJECT);
    assert_eq!(output["sessionId"], SESSION);
    assert_eq!(output["sources"][0]["title"], "Fix the sync bug");
    assert!(output.get("markdown").is_none(), "{output}");
    assert_eq!(fs::read_to_string(&out).unwrap(), MARKDOWN);
}

#[test]
fn prints_a_session_outside_a_linked_checkout() {
    let server = service(|_| reply(200, handoff("orka-handoff.md")));
    let home = Home::new();
    home.sign_in(&server.origin, json!({"write":false}));
    let run = home.run(&home.path, &["open", SESSION, "--project", PROJECT]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert!(run.stdout.starts_with(MARKDOWN), "{}", run.stdout);
    assert!(
        run.stdout.ends_with(&format!("\n\n{STARTER}\n")),
        "{}",
        run.stdout
    );
    assert!(!home.path.join(".thencee/handoffs").exists());

    let run = home.run(
        &home.path,
        &["open", SESSION, "--project", PROJECT, "--json"],
    );
    let output = run.json();
    assert_eq!(output["markdown"], MARKDOWN);
    assert_eq!(output["path"], Value::Null);
    assert_eq!(output["starterPrompt"], STARTER);

    // A checkout that isn't linked gets nothing written either.
    let checkout = Checkout::new("app", None);
    let run = home.run(&checkout.root, &["open", SESSION, "--project", PROJECT]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(!checkout.root.join(".thencee").exists());
}

#[test]
fn opens_where_the_desktop_app_is_installed() {
    let server = service(|_| reply(200, handoff("orka-handoff.md")));
    let home = Home::new();
    home.sign_in(&server.origin, json!({"write":false}));
    home.install_desktop();
    let checkout = Checkout::new("app", None);
    link(&home, &checkout, &server.origin);
    let run = home.run(&checkout.root, &["open", SESSION]);
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert!(saved(&checkout, "orka-handoff.md").exists());
}

#[test]
fn session_refusals_are_explained() {
    let refusals: Vec<(&str, u16, Value)> = vec![
        (
            "00000000-0000-4000-8000-000000000001",
            403,
            json!({"code":"cli_route_unavailable","error":"thencee can't use this request."}),
        ),
        (
            "00000000-0000-4000-8000-000000000002",
            404,
            json!({"error":"Not found"}),
        ),
        (
            "00000000-0000-4000-8000-000000000003",
            403,
            json!({"code":"not_granted","error":"This thencee sign-in doesn't include sessions."}),
        ),
        (
            "00000000-0000-4000-8000-000000000004",
            404,
            json!({"error":"Source unavailable"}),
        ),
        (
            "00000000-0000-4000-8000-000000000005",
            403,
            json!({"code":"not_granted","error":"Project access denied"}),
        ),
        (
            "00000000-0000-4000-8000-000000000006",
            403,
            json!({"code":"project_archived","error":"Project access denied"}),
        ),
        (
            "00000000-0000-4000-8000-000000000007",
            409,
            json!({"error":"Session changed since expectedRevision."}),
        ),
        (
            "00000000-0000-4000-8000-000000000008",
            401,
            json!({"error":"This thencee sign-in expired or was revoked."}),
        ),
    ];
    let answers = refusals.clone();
    let server = service(move |request| {
        let session = request.json()["sessionId"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let (_, status, body) = answers.iter().find(|(id, _, _)| *id == session).unwrap();
        reply(*status, body.clone())
    });
    let home = Home::new();
    home.sign_in(&server.origin, json!({"write":false}));
    let checkout = Checkout::new("app", None);
    link(&home, &checkout, &server.origin);
    let expected = [
        (
            1,
            "This server doesn't offer opening sessions from thencee yet.",
        ),
        (
            1,
            "This server doesn't offer opening sessions from thencee yet.",
        ),
        (
            1,
            "This thencee sign-in doesn't include sessions. Reconnect",
        ),
        (
            1,
            "Session 00000000-0000-4000-8000-000000000004 isn't in project",
        ),
        (1, "This thencee sign-in doesn't include project"),
        (
            1,
            "Project 6f1c2b8e-1d2a-4c3b-9e8f-0a1b2c3d4e5f is archived.",
        ),
        (1, "Session changed since expectedRevision."),
        (3, "This thencee sign-in expired or was revoked."),
    ];
    for ((session, _, _), (code, message)) in refusals.iter().zip(expected) {
        let run = home.run(&checkout.root, &["open", session, "--json"]);
        assert_eq!(run.code, code, "{session}: {}", run.stdout);
        run.fails_with(
            if code == 3 {
                "sign_in_required"
            } else {
                "failed"
            },
            message,
        );
    }
    assert!(!checkout.root.join(".thencee/handoffs").exists());
}

#[test]
fn a_session_needs_its_project() {
    let server = service(|_| reply(200, handoff("orka-handoff.md")));
    let home = Home::new();
    home.sign_in(&server.origin, json!({"write":false}));
    let run = home.run(&home.path, &["open", SESSION, "--json"]);
    run.fails_with("failed", "Pass --project <id> with the session's project");
    let run = home.run(
        &home.path,
        &["open", SESSION, "--project", "team", "--json"],
    );
    assert_eq!(run.code, 2);
    run.fails_with("usage", "--project needs a project ID");
    // A checkout linked on another server needs --project.
    let checkout = Checkout::new("app", None);
    link(&home, &checkout, "https://other.example.test");
    let run = home.run(&checkout.root, &["open", SESSION, "--json"]);
    run.fails_with("failed", "This checkout was linked on another server.");
    assert!(server.find("POST", "/v2/cli/handoff").is_empty());
    // Without a sign-in, a session can't open.
    let run = Home::new().run(
        &home.path,
        &["open", SESSION, "--project", PROJECT, "--json"],
    );
    assert_eq!(run.code, 3);
    for input in [
        "not-a-session",
        "https://dashboard.example.test/library",
        "123",
    ] {
        let run = home.run(&home.path, &["open", input, "--json"]);
        assert_eq!(run.code, 2, "{input}: {}", run.stdout);
    }
}

#[test]
fn opens_a_handoff_link_without_a_sign_in() {
    let dashboard = dashboard();
    let home = Home::new();
    let checkout = Checkout::new("app", None);
    link(&home, &checkout, "https://api.example.test");
    let address = format!("{}/handoff/{HANDOFF}", dashboard.origin);
    let run = home.run(&checkout.root, &["open", &address]);
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    let path = saved(&checkout, "fix-the-sync-bug.md");
    assert_eq!(fs::read_to_string(&path).unwrap(), PROMPT);
    assert!(run
        .stdout
        .starts_with(&format!("Saved the handoff to {}.\n", path.display())));
    let sent = dashboard.find("GET", &format!("/handoff/{HANDOFF}/download"));
    assert_eq!(sent[0].query("format").as_deref(), Some("md"));
    assert_eq!(sent[0].bearer(), None);
    assert_eq!(git(&checkout.root, &["status", "--porcelain"]), "");

    // Outside a linked checkout the prompt is printed, and a link to the
    // download works as well as one to the page.
    let run = home.run(
        &home.path,
        &["open", &format!("{address}/download?format=zip"), "--json"],
    );
    assert_eq!(run.code, 0, "{}", run.stderr);
    assert_eq!(run.json()["markdown"], PROMPT);
    let run = home.run(&home.path, &["open", &address]);
    assert_eq!(run.stdout, PROMPT);
    assert!(dashboard
        .requests()
        .iter()
        .all(|request| request.query("format").as_deref() == Some("md")));
    // --project is for sessions.
    let run = home.run(&home.path, &["open", &address, "--project", PROJECT]);
    assert_eq!(run.code, 2);
}

#[test]
fn handoff_link_failures_are_explained() {
    let dashboard = dashboard();
    let home = Home::new();
    let gone = format!("{}/handoff/{}", dashboard.origin, "f".repeat(64));
    let run = home.run(&home.path, &["open", &gone, "--json"]);
    assert_eq!(run.code, 1);
    run.fails_with(
        "failed",
        "This handoff link is unavailable, expired, or was revoked.",
    );
    // A project handoff needs a Dashboard sign-in.
    let run = home.run(
        &home.path,
        &[
            "open",
            &format!("{}/handoff/{SESSION}", dashboard.origin),
            "--json",
        ],
    );
    run.fails_with(
        "failed",
        "This handoff link needs a sign-in to the Orka Dashboard",
    );
    // A page that isn't a handoff's Markdown is refused.
    let site = Server::start(|_| bytes(b"<html></html>").header("Content-Type", "text/html"));
    let run = home.run(
        &home.path,
        &[
            "open",
            &format!("{}/handoff/{HANDOFF}", site.origin),
            "--json",
        ],
    );
    run.fails_with(
        "failed",
        &format!("{} didn't answer with a handoff.", site.origin),
    );
}

#[test]
fn saved_handoffs_stay_in_their_folder() {
    let names = std::sync::Mutex::new(vec!["../../escaped.md", ".hidden", "CON.md"]);
    let server = service(move |_| {
        let name = names.lock().unwrap().remove(0);
        reply(200, handoff(name))
    });
    let home = Home::new();
    home.sign_in(&server.origin, json!({"write":false}));
    let checkout = Checkout::new("app", None);
    link(&home, &checkout, &server.origin);
    for name in ["escaped.md", "hidden.md", "handoff-CON.md"] {
        let run = home.run(&checkout.root, &["open", SESSION]);
        assert_eq!(run.code, 0, "{}", run.stderr);
        assert_eq!(
            fs::read_to_string(saved(&checkout, name)).unwrap(),
            MARKDOWN
        );
    }
    assert!(!checkout.root.parent().unwrap().join("escaped.md").exists());
    assert_eq!(
        fs::read_dir(checkout.root.join(".thencee/handoffs"))
            .unwrap()
            .count(),
        3
    );
}

#[cfg(unix)]
#[test]
fn links_in_the_way_are_left_alone() {
    let server = service(|_| reply(200, handoff("orka-handoff.md")));
    let home = Home::new();
    home.sign_in(&server.origin, json!({"write":false}));
    let checkout = Checkout::new("app", None);
    link(&home, &checkout, &server.origin);
    let elsewhere = tempfile::tempdir().unwrap();
    fs::create_dir_all(checkout.root.join(".thencee")).unwrap();
    std::os::unix::fs::symlink(elsewhere.path(), checkout.root.join(".thencee/handoffs")).unwrap();
    let run = home.run(&checkout.root, &["open", SESSION, "--json"]);
    assert_eq!(run.code, 1);
    run.fails_with("failed", "");
    assert_eq!(fs::read_dir(elsewhere.path()).unwrap().count(), 0);

    // A link at the file's own place counts as a file that is there.
    fs::remove_file(checkout.root.join(".thencee/handoffs")).unwrap();
    fs::create_dir_all(checkout.root.join(".thencee/handoffs")).unwrap();
    let target = elsewhere.path().join("target.md");
    std::os::unix::fs::symlink(&target, saved(&checkout, "orka-handoff.md")).unwrap();
    let run = home.run(&checkout.root, &["open", SESSION, "--json"]);
    run.fails_with(
        "failed",
        &format!(
            "{} already exists.",
            saved(&checkout, "orka-handoff.md").display()
        ),
    );
    assert!(!target.exists());

    // So does --out.
    let out = checkout.root.join("out.md");
    std::os::unix::fs::symlink(&target, &out).unwrap();
    let run = home.run(
        &checkout.root,
        &["open", SESSION, "--out", "out.md", "--json"],
    );
    run.fails_with("failed", &format!("{} is a symlink", out.display()));
    assert!(!target.exists());
}
