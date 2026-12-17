//! Exercise the public command boundary with synthetic native history and
//! an isolated service. A listing, review or export must not need the network.
mod common;
use common::*;
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

const KEY: &str = "f9f5a658-1667-455e-ae10-d487df47b106";
const PROJECT: &str = "91f04e32-18f1-4351-9f20-0eb3814ce873";
const ROUTE: &str = "/v2/cli/handoffs";
const TITLE: &str = "Fix the search field";
const SECRET: &str = "sk-abcdefghijklmnopqrstuvwxyz";

fn history(home: &Home, repo: &Checkout, key: &str) -> PathBuf {
    let folder =
        orka_sync::native_session::claude_directory(&home.path.join(".claude"), &repo.root);
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(format!("{key}.jsonl"));
    let mut visits = String::new();
    for record in [
        json!({"type":"user","sessionId":key,"cwd":repo.root,"gitBranch":"main","message":{"role":"user","content":"Original request"}}),
        json!({"type":"user","isCompactSummary":true,"message":{"role":"user","content":"Generated context"}}),
        json!({"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":format!("Answer with {SECRET}")},{"type":"tool_use","input":{"command":"hidden"}}]}}),
        json!({"type":"custom-title","sessionId":key,"customTitle":TITLE}),
    ] {
        visits.push_str(&format!("{record}\n"));
    }
    fs::write(&path, visits).unwrap();
    path
}

fn checkout() -> (Home, Checkout) {
    let home = Home::new();
    let repo = Checkout::new("working tree", None);
    history(&home, &repo, KEY);
    (home, repo)
}

fn review(home: &Home, repo: &Checkout) -> String {
    let output = home.run(
        &repo.root,
        &["handoff", "preview", "--session", KEY, "--json"],
    );
    let data = output.json();
    assert_eq!(output.code, 0, "{data}");
    assert_eq!(data["messageCount"], 2);
    assert_eq!(data["redactions"], 1);
    assert!(!output.stdout.contains("Original request"));
    data["reviewId"].as_str().unwrap().to_string()
}

#[test]
fn local_review_and_private_export_do_not_sign_in_link_or_send() {
    let (home, repo) = checkout();
    home.install_desktop();
    let list = home.run(&repo.root, &["sessions", "list", "--json"]);
    assert_eq!(list.json()["items"][0]["title"], TITLE);
    assert_eq!(list.json()["items"][0]["branch"], "main");
    let service = Server::start(|_| reply(500, Value::Null));
    home.sign_in(&service.origin, json!({}));
    repo.write("notes.md", "Selected memory");
    let preview = home.run(
        &repo.root,
        &[
            "handoff",
            "preview",
            "--session",
            "search FIELD",
            "--memory",
            "notes.md",
            "--json",
        ],
    );
    let data = preview.json();
    assert_eq!(data["state"], "reviewed", "{data}");
    assert_eq!(data["memory"], "notes.md");
    let key = data["reviewId"].as_str().unwrap();
    let metadata = home
        .read_state(&format!("handoff-reviews/{key}.json"))
        .to_string();
    let export = [
        "handoff",
        "export",
        "--review",
        key,
        "--out",
        "review.md",
        "--json",
    ];
    assert_eq!(home.run(&repo.root, &export).json()["state"], "exported");
    let md = repo.read("review.md");
    for excluded in [SECRET, "Generated context", "hidden"] {
        assert!(!md.contains(excluded));
    }
    for included in ["Original request", "[REDACTED]", "Selected memory"] {
        assert!(md.contains(included));
        assert!(!metadata.contains(included));
        assert!(!preview.stdout.contains(included));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(repo.root.join("review.md"))
                .unwrap()
                .permissions()
                .mode()
                & 0o077,
            0
        );
    }
    repo.write("review.md", "existing file");
    assert_eq!(home.run(&repo.root, &export).code, 1);
    assert_eq!(repo.read("review.md"), "existing file");
    repo.write("notes.md", "Replacement");
    assert_eq!(
        home.run(
            &repo.root,
            &["handoff", "create", "--review", key, "--unlisted"]
        )
        .code,
        1
    );
    assert!(service.requests().is_empty());
}

#[test]
fn ambiguous_titles_changed_revisions_and_missing_audience_stop_before_auth() {
    let (home, repo) = checkout();
    history(&home, &repo, PROJECT);
    let ambiguous = home
        .run(
            &repo.root,
            &["handoff", "preview", "--session", TITLE, "--json"],
        )
        .json();
    assert_eq!(ambiguous["ok"], false);
    assert_eq!(ambiguous["items"].as_array().unwrap().len(), 2);
    let key = review(&home, &repo);
    for options in [
        vec![],
        vec!["--project", PROJECT, "--unlisted"],
        vec!["--unlisted", "--unlisted"],
    ] {
        let mut args = vec!["handoff", "create", "--review", &key];
        args.extend(options);
        assert_eq!(home.run(&repo.root, &args).code, 2);
    }
    assert_eq!(
        home.run(
            &repo.root,
            &["handoff", "create", "--review", &key, "--unlisted"]
        )
        .code,
        3
    );
    let file = history(&home, &repo, KEY);
    fs::write(
        &file,
        fs::read_to_string(&file)
            .unwrap()
            .replace("Original", "Modified"),
    )
    .unwrap();
    let run = home.run(
        &repo.root,
        &[
            "handoff", "export", "--review", &key, "--out", "new.md", "--json",
        ],
    );
    assert_eq!(run.code, 1);
    assert!(run.stdout.contains("changed"));
    assert!(!repo.root.join("new.md").exists());
}

fn service(write: bool, submit: impl Fn(Value) -> Response + Send + Sync + 'static) -> Server {
    Server::start(move |r| {
        if r.path() == "/v2/instance" {
            assert!(r.bearer().is_none());
            return reply(
                200,
                json!({"cliLogin":1,"cliBrowserHandoffs":1,"auth":{"browserOrigin":"https://app.example"}}),
            );
        }
        assert_eq!(r.bearer(), Some(CREDENTIAL));
        let token = "a".repeat(64);
        match (r.method.as_str(), r.path()) {
            ("GET", "/v2/cli/credential") => reply(
                200,
                json!({"accountId":ACCOUNT,"grant":{"handoffs":true,"createHandoffs":true,"write":write,"personal":true,"projectIds":[PROJECT]}}),
            ),
            ("GET", ROUTE) => reply(
                200,
                json!({"items":[{"id":KEY,"title":TITLE,"projectId":null,"messageCount":2,"expiresAt":"2099-01-03T00:00:00Z","url":token}]}),
            ),
            ("POST", ROUTE) => submit(r.json()),
            ("DELETE", path) if path == format!("{ROUTE}/{KEY}") => reply(204, Value::Null),
            _ => reply(404, Value::Null),
        }
    })
}

fn success(suffix: &str) -> Response {
    reply(
        201,
        json!({"id":KEY,"createdAt":"2099-01-01T00:00:00Z","expiresAt":"2099-01-03T00:00:00Z","url":format!("https://app.example/handoff/{suffix}")}),
    )
}

#[test]
fn export_and_create_use_the_same_review_while_the_transcript_grows() {
    let (home, repo) = checkout();
    let server = service(true, |_| success(KEY));
    home.sign_in(&server.origin, json!({}));
    let file = history(&home, &repo, KEY);
    let mut writer = fs::OpenOptions::new().append(true).open(file).unwrap();
    let answer = json!({"type":"assistant","message":{"role":"assistant","content":"Later reply"}})
        .to_string();
    writer.write_all(&answer.as_bytes()[..12]).unwrap();
    writer.flush().unwrap();

    let key = review(&home, &repo);

    writeln!(writer, "{}", &answer[12..]).unwrap();
    let renamed = json!({"type":"custom-title","sessionId":KEY,"customTitle":"Later title"});
    writeln!(writer, "{renamed}").unwrap();
    writer.flush().unwrap();
    let export = home.run(
        &repo.root,
        &[
            "handoff",
            "export",
            "--review",
            &key,
            "--out",
            "review.md",
            "--json",
        ],
    );
    assert_eq!(export.json()["messageCount"], 2);
    assert!(repo.read("review.md").contains("Original request"));
    assert!(!repo.read("review.md").contains("Later reply"));

    let created = home.run(
        &repo.root,
        &[
            "handoff",
            "create",
            "--review",
            &key,
            "--project",
            PROJECT,
            "--json",
        ],
    );
    assert_eq!(created.json()["state"], "created");
    let sent = server.find("POST", ROUTE);
    assert_eq!(sent.len(), 1);
    let body = sent[0].json();
    assert_eq!(body["title"], TITLE);
    assert_eq!(body["turns"].as_array().unwrap().len(), 2);
    assert!(!body.to_string().contains("Later reply"));
}

#[test]
fn a_project_review_yields_one_member_link_and_an_explicit_revoke() {
    let (home, repo) = checkout();
    let server = service(true, |_| success(KEY));
    home.sign_in(&server.origin, json!({}));
    let key = review(&home, &repo);
    let create = [
        "handoff",
        "create",
        "--review",
        &key,
        "--project",
        PROJECT,
        "--json",
    ];
    let data = home.run(&repo.root, &create).json();
    assert_eq!(data["state"], "created", "{data}");
    assert_eq!(data["projectId"], PROJECT);
    assert_eq!(data["audience"], "project");
    assert_eq!(home.run(&repo.root, &create).code, 1);
    let sent = server.find("POST", ROUTE);
    assert_eq!(sent.len(), 1);
    let mut body = sent[0].json();
    assert_eq!(body["projectId"], PROJECT);
    assert_eq!(body["audience"], "project");
    assert_eq!(body["includeToolCalls"], false);
    assert_eq!(body["memories"], json!([]));
    for field in ["projectId", "audience", "requestId"] {
        body.as_object_mut().unwrap().remove(field);
    }
    assert_eq!(data["payloadBytes"], body.to_string().len());
    for excluded in [SECRET, "Generated context", "hidden"] {
        assert!(!body.to_string().contains(excluded));
    }
    let list = home.run(&repo.root, &["handoff", "list", "--json"]);
    assert_eq!(list.json()["items"][0]["audience"], "unlisted");
    assert!(!list.stdout.contains(&"a".repeat(64)));
    assert_eq!(
        home.run(&repo.root, &["handoff", "revoke", KEY, "--json"])
            .json()["state"],
        "revoked"
    );
}

#[test]
fn a_missing_receipt_needs_explicit_retry_and_same_audience() {
    let (home, repo) = checkout();
    let transcript = history(&home, &repo, KEY);
    let attempts = AtomicUsize::new(0);
    let server = service(true, move |_| {
        if attempts.fetch_add(1, Ordering::SeqCst) == 0 {
            success(KEY)
        } else {
            success(&"a".repeat(64))
        }
    });
    home.sign_in(&server.origin, json!({}));
    let key = review(&home, &repo);
    let mut args = vec![
        "handoff",
        "create",
        "--review",
        &key,
        "--unlisted",
        "--json",
    ];
    for _ in 0..2 {
        let data = home.run(&repo.root, &args).json();
        assert_eq!(data["state"], "unconfirmed", "{data}");
        assert!(data["url"].is_null());
    }
    assert_eq!(
        home.run(
            &repo.root,
            &[
                "handoff",
                "create",
                "--review",
                &key,
                "--retry",
                "--project",
                PROJECT
            ]
        )
        .code,
        1
    );
    let later =
        json!({"type":"assistant","message":{"role":"assistant","content":"A reply during retry"}});
    writeln!(
        fs::OpenOptions::new()
            .append(true)
            .open(transcript)
            .unwrap(),
        "{later}"
    )
    .unwrap();
    args.push("--retry");
    assert_eq!(home.run(&repo.root, &args).json()["state"], "created");
    let sent = server.find("POST", ROUTE);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].body, sent[1].body);
    assert_eq!(sent[0].json()["audience"], "unlisted");
    assert!(sent[0].json().get("projectId").is_none());
}

#[test]
fn disabled_service_changed_sign_in_and_live_denial_do_not_upload() {
    let (home, repo) = checkout();
    let disabled = Server::start(|_| reply(200, json!({"browserHandoffs":1})));
    home.sign_in(&disabled.origin, json!({}));
    let key = review(&home, &repo);
    let create = [
        "handoff",
        "create",
        "--review",
        &key,
        "--unlisted",
        "--json",
    ];
    assert_eq!(home.run(&repo.root, &create).code, 1);
    assert_eq!(
        home.run(&repo.root, &["handoff", "status", "--json"])
            .json()["browser"],
        false
    );
    assert!(disabled.requests().iter().all(|r| r.bearer().is_none()));
    let denied = service(false, |_| reply(500, Value::Null));
    home.move_sign_in(&denied.origin);
    assert!(home
        .run(&repo.root, &create)
        .stdout
        .contains("sign-in changed"));
    assert!(denied.requests().is_empty());
    let second = review(&home, &repo);
    let result = home.run(
        &repo.root,
        &[
            "handoff",
            "create",
            "--review",
            &second,
            "--unlisted",
            "--json",
        ],
    );
    assert!(result.stdout.contains("write access"), "{}", result.stdout);
    assert!(denied.find("POST", ROUTE).is_empty());
}

#[test]
fn refusals_preserve_the_project_and_expired_reviews_are_discarded() {
    let (home, repo) = checkout();
    let server = service(true, |_| {
        reply(
            403,
            json!({"code":"not_granted","error":"Contributor access required."}),
        )
    });
    home.sign_in(&server.origin, json!({}));
    let key = review(&home, &repo);
    let denied = home.run(
        &repo.root,
        &[
            "handoff",
            "create",
            "--review",
            &key,
            "--project",
            PROJECT,
            "--json",
        ],
    );
    assert_eq!(denied.json()["state"], "refused");
    let changed = home.run(
        &repo.root,
        &[
            "handoff",
            "create",
            "--review",
            &key,
            "--unlisted",
            "--json",
        ],
    );
    assert!(changed.stdout.contains("different audience"));
    assert_eq!(server.find("POST", ROUTE).len(), 1);
    let name = format!("handoff-reviews/{key}.json");
    let mut old = home.read_state(&name);
    old["expires"] = json!(1);
    fs::write(home.state(&name), old.to_string()).unwrap();
    let expired = home.run(
        &repo.root,
        &["handoff", "export", "--out", "expired.md", "--review", &key],
    );
    assert!(expired.stderr.contains("expired"));
    review(&home, &repo);
    assert!(!home.state(&name).exists());
}

#[test]
fn running_out_of_browser_space_still_allows_a_complete_local_export() {
    let (home, repo) = checkout();
    let file = history(&home, &repo, KEY);
    let extra =
        json!({"type":"assistant","message":{"role":"assistant","content":"x".repeat(3_500_000)}});
    let lines = fs::read_to_string(&file).unwrap();
    fs::write(file, format!("{lines}{extra}\n")).unwrap();
    let data = home
        .run(
            &repo.root,
            &["handoff", "preview", "--session", KEY, "--json"],
        )
        .json();
    assert_eq!(data["fitsBrowser"], false, "{data}");
    let key = data["reviewId"].as_str().unwrap();
    let create = home.run(
        &repo.root,
        &["handoff", "create", "--review", key, "--unlisted"],
    );
    assert!(create.stderr.contains("Too large"));
    let saved = home.run(
        &repo.root,
        &[
            "handoff", "export", "--out", "large.md", "--review", key, "--json",
        ],
    );
    assert_eq!(saved.json()["visibleToGit"], true);
    assert!(repo.read("large.md").len() > 3_500_000);
}

#[test]
fn decoded_memory_has_an_individual_limit_and_counts_every_redaction() {
    let (home, repo) = checkout();
    let args = [
        "handoff",
        "preview",
        "--session",
        KEY,
        "--memory",
        "example.md",
        "--json",
    ];
    repo.write(
        "example.md",
        &format!("Literal \\u0000\n{SECRET}\n{SECRET}\n{SECRET}"),
    );
    let data = home.run(&repo.root, &args).json();
    assert_eq!(data["redactions"], 4, "{data}");
    repo.write("example.md", "Actual \0 byte");
    assert_eq!(home.run(&repo.root, &args).code, 1);
    repo.write("example.md", &"TOKEN=a\n".repeat(65536));
    let run = home.run(&repo.root, &args);
    assert_eq!(run.code, 1);
    assert!(run.stdout.contains("512 KiB after redaction"));
}
