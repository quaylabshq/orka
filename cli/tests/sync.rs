#![cfg(debug_assertions)]

mod common;

use common::*;
use serde_json::json;

const PROJECT: &str = "6f1c2b8e-1d2a-4c3b-9e8f-0a1b2c3d4e5f";
#[cfg(target_os = "linux")]
fn grant(projects: &[&str]) -> serde_json::Value {
    json!({"projectIds":projects,"write":true,"personal":true,"kinds":["memory","skill","session","plan"]})
}

const OTHER_ACCOUNT: &str = "d9aa01ef-ebca-4647-b1ae-23fb46214df8";

#[cfg(target_os = "linux")]
#[test]
fn explicit_target_flags_do_not_expand_the_live_cli_grant() {
    let home = Home::new();
    desktop(
        &home,
        r#"
if [ "$1" = --orka-version ]; then
    printf '%s\n' '{"version":"0.3.36","syncContract":2}'
    exit 0
fi
exit 5
"#,
    );
    let server = Server::start(|request| {
        assert_eq!(request.path(), "/v2/cli/credential");
        reply(200, json!({"accountId":ACCOUNT,"grant":grant(&[])}))
    });
    home.sign_in(&server.origin, json!({"projectIds":[PROJECT]}));
    let run = home.run(
        &home.path,
        &[
            "sync",
            "--json",
            "--server",
            &server.origin,
            "--account",
            ACCOUNT,
            "--project",
            PROJECT,
        ],
    );
    assert_eq!(server.find("GET", "/v2/cli/credential").len(), 1);
    assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
    assert!(run.json()["error"]["message"]
        .as_str()
        .unwrap()
        .contains("no matching project"));
}

#[cfg(target_os = "linux")]
#[test]
fn a_read_only_grant_never_starts_a_desktop_upload_pass() {
    let home = Home::new();
    let server = Server::start(|request| {
        assert_eq!(request.path(), "/v2/cli/credential");
        let mut grant = grant(&[PROJECT]);
        grant["write"] = json!(false);
        reply(200, json!({"accountId":ACCOUNT,"grant":grant}))
    });
    home.sign_in(&server.origin, grant(&[PROJECT]));
    desktop(&home, "exit 5");
    let run = home.run(
        &home.path,
        &[
            "sync",
            "--json",
            "--project",
            PROJECT,
            "--server",
            &server.origin,
            "--account",
            ACCOUNT,
        ],
    );
    assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
    assert!(run.json()["error"]["message"]
        .as_str()
        .unwrap()
        .contains("full Orka desktop sync"));
}

#[cfg(target_os = "linux")]
#[test]
fn a_team_only_or_kind_limited_grant_cannot_start_either_writer_on_a_linked_checkout() {
    for restriction in ["only me", "kind"] {
        let server = Server::start(move |request| match request.path() {
            "/v2/projects" => reply(
                200,
                json!([{"id":PROJECT,"name":"Consumer project","role":"member","knowledgeRole":"consumer","sources":[]}]),
            ),
            "/v2/cli/credential" => {
                let mut grant = grant(&[PROJECT]);
                if restriction == "only me" {
                    grant["personal"] = json!(false);
                } else {
                    grant["kinds"] = json!(["memory", "skill"]);
                }
                reply(200, json!({"accountId":ACCOUNT,"grant":grant}))
            }
            _ => reply(400, json!({"error":"Unexpected request"})),
        });
        let home = Home::new();
        home.sign_in(&server.origin, grant(&[PROJECT]));
        let checkout = Checkout::new("work", None);
        let link = home.run(&checkout.root, &["link", "--project", PROJECT]);
        assert_eq!(link.code, 0, "{}{}", link.stdout, link.stderr);
        desktop(
            &home,
            r#"printf 'started' > "$THENCEE_TEST_HOME/app-started"
exit 77"#,
        );

        let run = home.run(&checkout.root, &["sync", "--json", "--project", PROJECT]);
        assert_eq!(run.code, 1, "{}{}", run.stdout, run.stderr);
        assert!(run.json()["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Sync now"));
        assert!(!home.path.join("app-started").exists());
        assert!(!checkout.root.join(".thencee/memory/index.md").exists());
        assert!(server.find("GET", "/v2/sync/pull").is_empty());
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_desktop_without_the_script_gate_is_never_asked_to_sync() {
    let home = Home::new();
    let server =
        Server::start(|_| reply(200, json!({"accountId":ACCOUNT,"grant":grant(&[PROJECT])})));
    home.sign_in(&server.origin, grant(&[PROJECT]));
    desktop(
        &home,
        r#"
if [ "$1" = --orka-version ]; then
    printf '%s\n' '{"version":"0.3.36","syncContract":1}'
    exit 0
fi
exit 5
"#,
    );
    let run = home.run(&home.path, &["sync", "--json", "--project", PROJECT]);
    assert_eq!(run.code, 4, "{}{}", run.stdout, run.stderr);
    assert_eq!(run.json()["error"]["code"], "desktop_owns_sync");
}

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
    let server = Server::start(|request| {
        assert_eq!(request.path(), "/v2/cli/credential");
        assert_eq!(request.bearer(), Some(CREDENTIAL));
        reply(200, json!({"accountId":ACCOUNT,"grant":grant(&[PROJECT])}))
    });
    desktop(
        &home,
        &format!(
            r#"
if [ "$1" = --orka-version ]; then
    printf '%s\n' '{{"version":"0.3.36","syncContract":2}}'
    exit 0
fi
test -z "$THENCEE_TOKEN" || exit 9
test "$*" = '--orka-sync --json --expect-account {ACCOUNT} --expect-service {origin} --project {PROJECT} --wait 0' || exit 9
printf '%s\n' '{{"ok":true,"projects":[{{"id":"{PROJECT}","name":"Work","pulled":3,"pushed":1,"conflicts":0,"errors":[],"held":[{{"resourceId":"{PROJECT}","title":"Waiting skill","scripts":["scripts/check.sh"]}}]}}]}}'
"#,
            origin = server.origin
        ),
    );
    home.sign_in(&server.origin, grant(&[PROJECT]));
    let run = home.run_with(
        &home.path,
        &[
            "sync",
            "--json",
            "--server",
            &server.origin,
            "--account",
            ACCOUNT,
            "--project",
            PROJECT,
            "--full",
            "--wait",
            "0",
        ],
        &[
            ("THENCEE_TOKEN", CREDENTIAL),
            ("THENCEE_SERVER", &server.origin),
        ],
    );
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert_eq!(run.json()["mode"], "desktop");
    assert_eq!(run.json()["projects"][0]["pulled"], 3);
    assert_eq!(run.json()["held"][0]["projectId"], PROJECT);
    assert!(run.json()["held"][0]["next"]
        .as_str()
        .unwrap()
        .contains("--project"));
}

#[cfg(target_os = "linux")]
#[test]
fn an_authorized_run_names_the_signed_out_app() {
    let home = Home::new();
    let server = Server::start(|request| {
        assert_eq!(request.path(), "/v2/cli/credential");
        reply(200, json!({"accountId":ACCOUNT,"grant":grant(&[PROJECT])}))
    });
    home.sign_in(&server.origin, grant(&[PROJECT]));
    desktop(
        &home,
        r#"
if [ "$1" = --orka-version ]; then
    printf '%s\n' '{"version":"0.3.36","syncContract":2}'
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
            &server.origin,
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
        reply(200, json!({"accountId":ACCOUNT,"grant":grant(&[PROJECT])}))
    });
    home.sign_in(&server.origin, json!({"projectIds":[]}));
    desktop(
        &home,
        &format!(
            r#"
if [ "$1" = --orka-version ]; then
    printf '%s\n' '{{"version":"0.3.36","syncContract":2}}'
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

#[cfg(target_os = "linux")]
#[test]
fn a_terminal_can_approve_the_reported_exact_desktop_version_once() {
    use std::{
        fs::File,
        io::{Read, Write},
        os::fd::FromRawFd as _,
        process::Stdio,
    };
    const SKILL: &str = "bb88a91a-d753-4c21-83dc-b24519179a44";
    const SCRIPT: &str = "scripts/check.sh";
    let hash = digest(b"echo fixture");
    let fingerprint = digest(json!({(SCRIPT):[&hash,true]}).to_string().as_bytes());
    let server = Server::start(move |request| match request.path() {
        "/v2/cli/credential" => reply(200, json!({"accountId":ACCOUNT,"grant":grant(&[PROJECT])})),
        "/v2/sync/pull" => reply(
            200,
            json!({"events":[{"resource":{
                "resourceId":SKILL,"kind":"skill","logicalPath":"fixture","revision":1,
                "files":[{"path":SCRIPT,"hash":hash,"executable":true}]
            }}]}),
        ),
        _ => reply(400, json!({"error":"Unexpected fixture request"})),
    });
    let home = Home::new();
    home.sign_in(&server.origin, grant(&[PROJECT]));
    desktop(
        &home,
        &format!(
            r#"
if [ "$1" = --orka-version ]; then
    printf '%s\n' '{{"version":"0.3.36","syncContract":2}}'
    exit 0
fi
printf '%s\n' '{{"ok":true,"projects":[{{"id":"{PROJECT}","held":[{{"resourceId":"{SKILL}","title":"fixture","fingerprint":"{fingerprint}","scripts":["{SCRIPT}"]}}]}}]}}'
"#
        ),
    );
    let terminal = |args: &[&str], input: &[u8]| {
        let mut master = -1;
        let mut slave = -1;
        let opened = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        assert_eq!(opened, 0);
        let mut master = unsafe { File::from_raw_fd(master) };
        let slave = unsafe { File::from_raw_fd(slave) };
        let mut child = home
            .command(&home.path, args, &[])
            .stdin(Stdio::from(slave.try_clone().unwrap()))
            .stdout(Stdio::from(slave.try_clone().unwrap()))
            .stderr(Stdio::from(slave))
            .spawn()
            .unwrap();
        master.write_all(input).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if std::time::Instant::now() > deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("thencee didn't finish on the terminal");
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        let mut output = String::new();
        // After the slave closes, a Linux pty can answer EIO instead of EOF.
        let _ = master.read_to_string(&mut output);
        assert!(status.success(), "{output}");
        output
    };

    let json = terminal(&["sync", "--project", PROJECT, "--json"], b"");
    let json: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json["held"][0]["resourceId"], SKILL);
    assert!(server.find("GET", "/v2/sync/pull").is_empty());

    let args = &["sync", "--project", PROJECT];
    let output = terminal(args, b"y\n");
    assert!(output.contains("Approve scripts in skill"), "{output}");
    assert!(output.contains("Scripts approved"), "{output}");
    let again = terminal(args, b"");
    assert!(!again.contains("Approve scripts in skill"), "{again}");
    let marked = digest(
        json!([
            server.origin,
            ACCOUNT,
            PROJECT,
            SKILL,
            fingerprint,
            "approved"
        ])
        .to_string()
        .as_bytes(),
    );
    assert_eq!(
        std::fs::read(home.state(&format!("skill-approvals/{marked}"))).unwrap(),
        b"yes"
    );
}
