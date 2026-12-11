#![cfg(debug_assertions)]

mod common;

use common::*;
use serde_json::json;

const PROJECT: &str = "6f1c2b8e-1d2a-4c3b-9e8f-0a1b2c3d4e5f";
const OTHER_ACCOUNT: &str = "d9aa01ef-ebca-4647-b1ae-23fb46214df8";

#[cfg(target_os = "linux")]
fn desktop(home: &Home, program: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    let binary = home.path.join("system/usr/bin/orka");
    std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
    std::fs::write(&binary, format!("#!/bin/sh\n{program}")).unwrap();
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
}

#[cfg(target_os = "linux")]
#[test]
fn delegates_only_the_named_scope_after_probing_the_contract() {
    let home = Home::new();
    desktop(
        &home,
        &format!(
            r#"
if [ "$1" = --orka-version ]; then
    printf '%s\n' '{{"version":"0.3.36","syncContract":1}}'
    exit 0
fi
test -z "$THENCEE_TOKEN" || exit 9
test "$*" = '--orka-sync --json --expect-account {ACCOUNT} --expect-service https://orka.example.test --project {PROJECT} --wait 0' || exit 9
printf '%s\n' '{{"ok":true,"projects":[{{"id":"{PROJECT}","name":"Work","pulled":3,"pushed":1,"conflicts":0,"errors":[]}}]}}'
"#
        ),
    );
    let run = home.run_with(
        &home.path,
        &[
            "sync",
            "--json",
            "--server",
            "https://orka.example.test/",
            "--account",
            ACCOUNT,
            "--project",
            PROJECT,
            "--full",
            "--wait",
            "0",
        ],
        &[("THENCEE_TOKEN", CREDENTIAL)],
    );
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert_eq!(run.json()["mode"], "desktop");
    assert_eq!(run.json()["projects"][0]["pulled"], 3);
}

#[cfg(target_os = "linux")]
#[test]
fn an_unsigned_client_is_not_asked_to_sign_thencee_in_for_a_signed_out_app() {
    let home = Home::new();
    desktop(
        &home,
        r#"
if [ "$1" = --orka-version ]; then
    printf '%s\n' '{"version":"0.3.36","syncContract":1}'
    exit 0
fi
printf '%s\n' '{"ok":false,"error":{"code":"not_signed_in","message":"Sign in to Orka."}}'
exit 3
"#,
    );
    let run = home.run(
        &home.path,
        &[
            "sync",
            "--json",
            "--server",
            "https://orka.example.test",
            "--account",
            ACCOUNT,
            "--project",
            PROJECT,
        ],
    );
    assert_eq!(run.code, 4, "{}{}", run.stdout, run.stderr);
    assert_eq!(run.json()["error"]["code"], "desktop_not_signed_in");
}

#[cfg(target_os = "linux")]
#[test]
fn an_untargeted_command_delegates_the_live_grant_and_cannot_run_all_desktop_projects() {
    let home = Home::new();
    let server = Server::start(|request| {
        assert_eq!(request.path(), "/v2/cli/credential");
        reply(
            200,
            json!({"accountId":ACCOUNT,"grant":{"projectIds":[PROJECT]}}),
        )
    });
    home.sign_in(&server.origin, json!({"projectIds":[]}));
    desktop(
        &home,
        &format!(
            r#"
if [ "$1" = --orka-version ]; then
    printf '%s\n' '{{"version":"0.3.36","syncContract":1}}'
    exit 0
fi
test "$*" = '--orka-sync --json --expect-account {ACCOUNT} --expect-service {} --project {PROJECT}' || exit 9
printf '%s\n' '{{"ok":true,"projects":[{{"id":"{PROJECT}"}}]}}'
"#,
            server.origin
        ),
    );
    let run = home.run(
        &home.path,
        &[
            "sync",
            "--json",
            "--server",
            &server.origin,
            "--account",
            ACCOUNT,
        ],
    );
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert_eq!(run.json()["projects"][0]["id"], PROJECT);
}

#[test]
fn standalone_rejects_a_different_account_before_the_feed_is_read() {
    let server = Server::start(|request| match request.path() {
        "/v2/projects" => reply(
            200,
            json!([{"id":PROJECT,"name":"Work","role":"owner","sources":[]}]),
        ),
        _ => reply(400, json!({"error":"unexpected request"})),
    });
    let home = Home::new();
    home.sign_in(&server.origin, json!({"projectIds":[PROJECT]}));
    let checkout = Checkout::new("work", None);
    let linked = home.run(&checkout.root, &["link", "--project", PROJECT]);
    assert_eq!(linked.code, 0, "{}{}", linked.stdout, linked.stderr);
    let run = home.run(
        &checkout.root,
        &[
            "sync",
            "--json",
            "--server",
            &server.origin,
            "--account",
            OTHER_ACCOUNT,
        ],
    );
    assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
    assert_eq!(run.json()["error"]["code"], "sign_in_mismatch");
    assert!(server.find("GET", "/v2/sync/pull").is_empty());
}
