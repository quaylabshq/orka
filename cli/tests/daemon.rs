#![cfg(debug_assertions)]

mod common;

use common::*;
use serde_json::json;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

const PROJECT: &str = "6f1c2b8e-1d2a-4c3b-9e8f-0a1b2c3d4e5f";
const REMOVED: &str = "d9aa01ef-ebca-4647-b1ae-23fb46214df8";
const DEVICE: &str = "6fd621bd-5551-40d4-87a8-f8cedfb8d2cf";

fn setup(home: &Home, server: &str) {
    let file = home.state("daemon/setup.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(
        file,
        json!({
            "server":server,"account":ACCOUNT,"device":DEVICE,
            "binary":canonical(std::path::Path::new(env!("CARGO_BIN_EXE_thencee"))),
        })
        .to_string(),
    )
    .unwrap();
}

#[test]
fn scheduled_sync_retries_failures_inside_the_live_grant_and_uses_the_saved_sign_in() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let server = Server::start(move |request| {
        assert_eq!(request.bearer(), Some(CREDENTIAL));
        match request.path() {
            "/v2/projects" => reply(
                200,
                json!([
                    {"id":PROJECT,"name":"Work","role":"owner","sources":[]},
                    {"id":REMOVED,"name":"Removed","role":"owner","sources":[]}
                ]),
            ),
            "/v2/cli/credential" => reply(
                200,
                json!({"accountId":ACCOUNT,"grant":{"projectIds":[PROJECT]}}),
            ),
            "/v2/sync/pull" => {
                assert_eq!(request.query("projectId").as_deref(), Some(PROJECT));
                if attempts.fetch_add(1, Ordering::Relaxed) == 0 {
                    reply(503, json!({"error":"Try again"}))
                } else {
                    reply(200, json!({"events":[]}))
                }
            }
            "/v2/instance" => reply(200, json!({})),
            _ => reply(404, json!({"error":"Unexpected request"})),
        }
    });
    let home = Home::new();
    home.sign_in(&server.origin, json!({"projectIds":[PROJECT,REMOVED]}));
    let checkout = Checkout::new("work", None);
    let outside_grant = Checkout::new("removed", None);
    for (root, project) in [(&checkout.root, PROJECT), (&outside_grant.root, REMOVED)] {
        let link = home.run(root, &["link", "--project", project]);
        assert_eq!(link.code, 0, "{}{}", link.stdout, link.stderr);
    }
    setup(&home, &server.origin);

    let failed = home.run_with(
        &home.path,
        &["daemon", "run", "--json"],
        &[
            ("THENCEE_TOKEN", OTHER_CREDENTIAL),
            ("THENCEE_SERVER", "not-a-url"),
        ],
    );
    assert_eq!(failed.code, 1, "{}{}", failed.stdout, failed.stderr);
    assert_eq!(failed.json()["projects"][0]["outcome"], "failed");
    assert!(!checkout.root.join(".thencee/memory/index.md").exists());

    let retried = home.run(&home.path, &["daemon", "run", "--json"]);
    assert_eq!(retried.code, 0, "{}{}", retried.stdout, retried.stderr);
    assert_eq!(retried.json()["projects"].as_array().unwrap().len(), 1);
    assert!(checkout.root.join(".thencee/memory/index.md").is_file());
    assert!(!outside_grant.root.join(".thencee/memory/index.md").exists());
    assert_eq!(
        home.read_state("daemon/last-run.json")["outcome"],
        "finished"
    );

    home.install_desktop();
    let requests = server.requests().len();
    let paused = home.run(&home.path, &["daemon", "run", "--json"]);
    assert_eq!(paused.code, 4);
    assert_eq!(paused.json()["error"]["code"], "desktop_owns_sync");
    assert_eq!(server.requests().len(), requests);
}
