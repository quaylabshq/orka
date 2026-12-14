#![cfg(debug_assertions)]

mod common;

use common::*;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

const NPM: (&str, &str) = ("THENCEE_LAUNCHER", "npm");

fn cargo() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_thencee"))
}

fn as_version(version: &str) -> [(&str, &str); 1] {
    [("THENCEE_TEST_VERSION", version)]
}

/// Another build of thencee: this one with `trailer` after it, which changes
/// its checksum and nothing it does.
fn variant(home: &Home, trailer: &str) -> PathBuf {
    let folder = home.path.join("npm").join(trailer);
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(if cfg!(windows) {
        "thencee.exe"
    } else {
        "thencee"
    });
    let mut bytes = fs::read(cargo()).unwrap();
    bytes.extend_from_slice(trailer.as_bytes());
    fs::write(&path, bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    // A process that another test starts holds the files this one writes
    // until it starts its own program, and Linux won't run a file that is
    // open for writing. Once it runs, nothing holds it.
    while let Err(error) = home
        .program(&path, &home.path, &["--version"], &[])
        .output()
    {
        assert_eq!(
            error.kind(),
            std::io::ErrorKind::ExecutableFileBusy,
            "{error}"
        );
        thread::sleep(Duration::from_millis(10));
    }
    path
}

fn record(home: &Home) -> Value {
    home.read_state("bin/version.json")
}

fn pinned_bytes(home: &Home) -> Vec<u8> {
    fs::read(home.pinned()).unwrap()
}

#[test]
fn npm_replaces_the_pinned_copy_only_with_a_newer_thencee() {
    let home = Home::new();
    let first = home.run_with(&home.path, &["install", "--json"], &as_version("0.2.0"));
    assert_eq!(first.code, 0, "{}{}", first.stdout, first.stderr);
    let json = first.json();
    assert_eq!(json["change"], "installed");
    assert_eq!(json["version"], "0.2.0");
    assert_eq!(json["daemon"], "not_installed");
    assert_eq!(json["path"], home.pinned().display().to_string());
    assert_eq!(pinned_bytes(&home), fs::read(cargo()).unwrap());
    assert_eq!(
        record(&home)["thencee"],
        json!({"version":"0.2.0","sha256":digest(&fs::read(cargo()).unwrap()),"size":fs::metadata(cargo()).unwrap().len()})
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&home.pinned()), 0o755);
        assert_eq!(mode(&home.state("bin")), 0o700);
    }
    // The copy runs on its own, signature and all.
    let alone = home.run_program(&home.pinned(), &["--version"], &[]);
    assert_eq!(alone.code, 0, "{}", alone.stderr);
    assert!(alone.stdout.starts_with("thencee "), "{}", alone.stdout);
    #[cfg(target_os = "macos")]
    {
        let verify = |path: &Path| {
            std::process::Command::new("/usr/bin/codesign")
                .args(["--verify", "--strict"])
                .arg(path)
                .status()
                .unwrap()
                .success()
        };
        assert_eq!(verify(&home.pinned()), verify(cargo()));
    }

    // An older thencee that npm starts leaves the copy as it is.
    let older = home.run_with(&home.path, &["--version"], &[NPM, as_version("0.1.0")[0]]);
    assert_eq!(older.code, 0, "{}", older.stderr);
    assert_eq!(older.stderr, "");
    assert_eq!(record(&home)["thencee"]["version"], "0.2.0");

    // A newer one replaces it, whole, and says so.
    let newer = variant(&home, "newer");
    let updated = home.run_program(&newer, &["--version"], &[NPM, as_version("0.3.0")[0]]);
    assert_eq!(updated.code, 0, "{}", updated.stderr);
    assert!(
        updated.stderr.contains("background sync run is now 0.3.0."),
        "{}",
        updated.stderr
    );
    assert_eq!(pinned_bytes(&home), fs::read(&newer).unwrap());
    assert_eq!(record(&home)["thencee"]["version"], "0.3.0");
    assert_eq!(
        record(&home)["thencee"]["sha256"],
        digest(&fs::read(&newer).unwrap())
    );
    assert_eq!(
        home.run_program(&home.pinned(), &["--version"], &[]).code,
        0
    );

    // A newer thencee that npm didn't start leaves it too, and status says
    // an update is pending.
    let status = home.run_with(&home.path, &["status", "--json"], &as_version("0.4.0"));
    let pinned = &status.json()["pinned"];
    assert_eq!(pinned["version"], "0.3.0");
    assert_eq!(pinned["running"], "0.4.0");
    assert_eq!(pinned["updatePending"], true);
    assert_eq!(pinned["intact"], true);
    assert_eq!(pinned["path"], home.pinned().display().to_string());
    let text = home.run_with(&home.path, &["status"], &as_version("0.4.0"));
    assert!(
        text.stdout.contains(&format!(
            "Pinned copy: thencee 0.3.0 at {}. Run thencee install to update it to 0.4.0.",
            home.pinned().display()
        )),
        "{}",
        text.stdout
    );

    // `install` from an older thencee keeps the newer copy; --force doesn't.
    let kept = home.run_with(&home.path, &["install", "--json"], &as_version("0.1.0"));
    assert_eq!(kept.code, 0, "{}{}", kept.stdout, kept.stderr);
    assert_eq!(kept.json()["change"], Value::Null);
    assert_eq!(kept.json()["version"], "0.3.0");
    assert_eq!(pinned_bytes(&home), fs::read(&newer).unwrap());
    let forced = home.run_with(
        &home.path,
        &["install", "--force", "--json"],
        &as_version("0.1.0"),
    );
    assert_eq!(forced.code, 0, "{}{}", forced.stdout, forced.stderr);
    assert_eq!(forced.json()["change"], "replaced");
    assert_eq!(forced.json()["previous"], "0.3.0");
    assert_eq!(record(&home)["thencee"]["version"], "0.1.0");
    assert_eq!(pinned_bytes(&home), fs::read(cargo()).unwrap());
}

#[test]
fn the_full_package_pins_its_engine_beside_thencee() {
    let home = Home::new();
    let engine_name = if cfg!(windows) {
        "thencee-engine.exe"
    } else {
        "thencee-engine"
    };
    // @thencee/full keeps its engine beside thencee.
    let full = variant(&home, "full");
    let engine = full.with_file_name(engine_name);
    fs::write(&engine, "engine 0.2.0").unwrap();
    let installed = home.run_program(&full, &["install", "--json"], &as_version("0.2.0"));
    assert_eq!(
        installed.code, 0,
        "{}{}",
        installed.stdout, installed.stderr
    );
    assert_eq!(installed.json()["engine"], "0.2.0");
    assert_eq!(installed.json()["engineChange"], "installed");
    let pinned_engine = home.state("bin").join(engine_name);
    assert_eq!(fs::read(&pinned_engine).unwrap(), b"engine 0.2.0");
    assert_eq!(
        record(&home)["engine"],
        json!({"version":"0.2.0","sha256":digest(b"engine 0.2.0"),"size":12})
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&pinned_engine).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
    }

    // A newer thencee without an engine updates thencee and keeps the engine.
    let standard = home.run_with(&home.path, &["--version"], &[NPM, as_version("0.3.0")[0]]);
    assert!(
        standard.stderr.contains("is now 0.3.0."),
        "{}",
        standard.stderr
    );
    assert_eq!(record(&home)["thencee"]["version"], "0.3.0");
    assert_eq!(record(&home)["engine"]["version"], "0.2.0");
    assert_eq!(fs::read(&pinned_engine).unwrap(), b"engine 0.2.0");
    let status = home.run_with(&home.path, &["status"], &as_version("0.3.0"));
    assert!(
        status.stdout.contains(&format!(
            "Pinned copy: thencee 0.3.0 at {}, with engine 0.2.0\n",
            home.pinned().display()
        )),
        "{}",
        status.stdout
    );

    // A newer full release replaces both.
    fs::write(&engine, "engine 0.4.0").unwrap();
    let both = home.run_program(&full, &["--version"], &[NPM, as_version("0.4.0")[0]]);
    assert!(both.stderr.contains("is now 0.4.0."), "{}", both.stderr);
    assert_eq!(record(&home)["thencee"]["version"], "0.4.0");
    assert_eq!(record(&home)["engine"]["version"], "0.4.0");
    assert_eq!(fs::read(&pinned_engine).unwrap(), b"engine 0.4.0");
    assert_eq!(pinned_bytes(&home), fs::read(&full).unwrap());
}

#[test]
fn the_same_version_repairs_a_damaged_copy_and_an_older_one_cannot() {
    let home = Home::new();
    assert_eq!(
        home.run_with(&home.path, &["install"], &as_version("0.2.0"))
            .code,
        0
    );
    fs::write(home.pinned(), "damaged").unwrap();
    let status = home.run_with(&home.path, &["status", "--json"], &as_version("0.2.0"));
    assert_eq!(status.json()["pinned"]["intact"], false);
    assert_eq!(status.json()["pinned"]["updatePending"], true);

    // npm's runs notice a copy of the wrong size.
    let repaired = home.run_with(&home.path, &["--version"], &[NPM, as_version("0.2.0")[0]]);
    assert!(
        repaired.stderr.contains("is now 0.2.0."),
        "{}",
        repaired.stderr
    );
    assert_eq!(pinned_bytes(&home), fs::read(cargo()).unwrap());

    // `install` checks every byte.
    let mut bytes = pinned_bytes(&home);
    bytes[0] ^= 1;
    fs::write(home.pinned(), &bytes).unwrap();
    let quick = home.run_with(&home.path, &["--version"], &[NPM, as_version("0.2.0")[0]]);
    assert_eq!(quick.stderr, "");
    let install = home.run_with(&home.path, &["install", "--json"], &as_version("0.2.0"));
    assert_eq!(install.code, 0, "{}{}", install.stdout, install.stderr);
    assert_eq!(install.json()["change"], "repaired");
    assert_eq!(pinned_bytes(&home), fs::read(cargo()).unwrap());

    // An older thencee doesn't replace a missing copy without --force.
    fs::remove_file(home.pinned()).unwrap();
    let older = home.run_with(&home.path, &["install", "--json"], &as_version("0.1.0"));
    older.fails_with("failed", "The pinned thencee 0.2.0 at ");
    assert!(older.json()["error"]["message"]
        .as_str()
        .unwrap()
        .contains("is damaged"));
    assert!(!home.pinned().exists());
    let forced = home.run_with(
        &home.path,
        &["install", "--force", "--json"],
        &as_version("0.1.0"),
    );
    assert_eq!(forced.code, 0, "{}{}", forced.stdout, forced.stderr);
    assert_eq!(pinned_bytes(&home), fs::read(cargo()).unwrap());
}

#[test]
fn concurrent_installs_leave_a_whole_copy_and_its_record_while_it_keeps_running() {
    let home = Home::new();
    assert_eq!(
        home.run_with(&home.path, &["install"], &as_version("0.1.0"))
            .code,
        0
    );
    let other = variant(&home, "other");
    let done = Arc::new(AtomicBool::new(false));
    // A hook or a scheduled pass starts the pinned copy throughout.
    let starts = thread::spawn({
        let done = done.clone();
        let pinned = home.pinned();
        let home = home.path.clone();
        move || {
            let (mut started, mut missing) = (0, 0);
            while !done.load(Ordering::Relaxed) {
                let run = std::process::Command::new(&pinned)
                    .arg("--version")
                    .env("THENCEE_TEST_HOME", &home)
                    .env_remove("THENCEE_LAUNCHER")
                    .output();
                match run {
                    Ok(output) => {
                        assert!(output.status.success(), "{output:?}");
                        assert!(output.stdout.starts_with(b"thencee "), "{output:?}");
                        started += 1;
                    }
                    // Windows can't swap a running program in one step: for
                    // a moment there is none to start.
                    Err(error) if cfg!(windows) => {
                        assert_eq!(error.kind(), std::io::ErrorKind::NotFound, "{error}");
                        missing += 1;
                    }
                    Err(error) => panic!("{error}"),
                }
            }
            (started, missing)
        }
    });
    let installs: Vec<_> = (0..8)
        .map(|index| {
            let (program, version) = if index % 2 == 0 {
                (cargo(), "0.5.0")
            } else {
                (other.as_path(), "0.6.0")
            };
            home.program(
                program,
                &home.path,
                &["install", "--force", "--json"],
                &as_version(version),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
        })
        .collect();
    let mut pinned = 0;
    for install in installs {
        let output = install.wait_with_output().unwrap();
        if output.status.success() {
            pinned += 1;
            continue;
        }
        // On a slow machine an install can wait out the others' turns. It
        // changes nothing and says to try again.
        let error = serde_json::from_slice::<Value>(&output.stdout).unwrap();
        assert_eq!(
            error["error"]["message"],
            "Another thencee is updating the pinned copy in ~/.thencee/bin. Try again.",
            "{output:?}"
        );
    }
    assert!(pinned > 0);
    done.store(true, Ordering::Relaxed);
    let (started, missing) = starts.join().unwrap();
    assert!(started > 0, "{started} {missing}");

    let record = record(&home);
    let pinned = pinned_bytes(&home);
    assert_eq!(record["thencee"]["sha256"], digest(&pinned));
    let expected = match record["thencee"]["version"].as_str().unwrap() {
        "0.5.0" => fs::read(cargo()).unwrap(),
        "0.6.0" => fs::read(&other).unwrap(),
        version => panic!("{version}"),
    };
    assert_eq!(pinned, expected);
    let mut names: Vec<_> = fs::read_dir(home.state("bin"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| !name.ends_with(".old"))
        .collect();
    names.sort();
    let binary = if cfg!(windows) {
        "thencee.exe"
    } else {
        "thencee"
    };
    assert_eq!(names, [binary, "version.json"]);
}

#[test]
fn install_waits_for_another_thencee_changing_the_copy() {
    let home = Home::new();
    fs::create_dir_all(home.state("bin")).unwrap();
    let held = fs::File::create(home.state("bin.lock")).unwrap();
    held.lock().unwrap();
    let mut install = home
        .command(&home.path, &["install", "--json"], &[])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_millis(1500));
    assert!(install.try_wait().unwrap().is_none());
    assert!(!home.pinned().exists());
    // npm's runs don't wait: the thencee holding the lock updates the copy.
    let skipped = home.run_with(&home.path, &["--version"], &[NPM]);
    assert_eq!(skipped.code, 0);
    assert_eq!(skipped.stderr, "");

    held.unlock().unwrap();
    let output = install.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(pinned_bytes(&home), fs::read(cargo()).unwrap());
}

#[test]
fn uninstall_removes_the_pinned_copy_and_its_folder_only() {
    let server = Server::start(|_| reply(404, json!({"error":"Unexpected request"})));
    let home = Home::new();
    home.sign_in(&server.origin, json!({"projectIds":[]}));
    assert_eq!(home.run(&home.path, &["install"]).code, 0);
    assert!(home.pinned().is_file());

    let removed = home.run(&home.path, &["uninstall", "--json"]);
    assert_eq!(removed.code, 0, "{}{}", removed.stdout, removed.stderr);
    assert_eq!(removed.json()["removed"], true);
    assert!(!home.state("bin").exists());
    for kept in ["config.json", "credentials.json"] {
        assert!(home.state(kept).is_file(), "{kept}");
    }
    let status = home.run(&home.path, &["status", "--json"]);
    assert_eq!(status.json()["pinned"], Value::Null);

    let again = home.run(&home.path, &["uninstall"]);
    assert_eq!(again.code, 0);
    assert!(
        again.stdout.starts_with("Nothing is pinned in "),
        "{}",
        again.stdout
    );
    // npm's runs never pin a copy that isn't there.
    let launched = home.run_with(&home.path, &["--version"], &[NPM]);
    assert_eq!(launched.stderr, "");
    assert!(!home.state("bin").exists());
}

#[cfg(unix)]
mod hooks_and_background_sync {
    use super::*;
    use std::io::Write as _;

    const PROJECT: &str = "a3d3be24-437f-4d36-95f9-b662942a0762";
    const CLAUDE_FILE: &str = ".claude/settings.local.json";

    fn hook_command(checkout: &Checkout) -> String {
        let settings: Value = serde_json::from_str(&checkout.read(CLAUDE_FILE)).unwrap();
        settings["hooks"]["UserPromptSubmit"][0]["hooks"][0]["command"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// Runs a hook command as Claude Code and Codex do, through a shell.
    fn fire(home: &Home, checkout: &Checkout, command: &str) -> std::process::Output {
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", command])
            .current_dir(&checkout.root)
            .env("THENCEE_TEST_HOME", &home.path)
            .env("HOME", &home.path)
            .env("PATH", "")
            .env_remove("THENCEE_TOKEN")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let input = json!({
            "hook_event_name":"UserPromptSubmit","cwd":checkout.root,"session_id":"s",
            "prompt":"Which release settings should I use?",
        });
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.to_string().as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    #[test]
    fn hooks_and_background_sync_move_to_the_pinned_copy_and_hooks_fail_open_without_it() {
        let server = Server::start(|request| match request.path() {
            "/v2/projects" => reply(
                200,
                json!([{"id":PROJECT,"name":"Team","role":"owner","sources":[]}]),
            ),
            "/v2/cli/credential" => reply(
                200,
                json!({"accountId":ACCOUNT,"grant":{"projectIds":[PROJECT],"kinds":["memory"]}}),
            ),
            _ => reply(404, json!({"error":"Unexpected request"})),
        });
        let home = Home::new();
        let checkout = Checkout::new("work", None);
        // A checkout that is deleted with its hook in it.
        let gone = Checkout::new("gone", None);
        home.sign_in(
            &server.origin,
            json!({"projectIds":[PROJECT],"kinds":["memory"]}),
        );
        for root in [&checkout.root, &gone.root] {
            let link = home.run(root, &["link", "--project", PROJECT]);
            assert_eq!(link.code, 0, "{}{}", link.stdout, link.stderr);
            let hook = home.run(root, &["hook", "install", "claude", "--json"]);
            assert_eq!(hook.code, 0, "{}{}", hook.stdout, hook.stderr);
        }
        let daemon = home.run(&home.path, &["daemon", "enable", "--json"]);
        assert_eq!(daemon.code, 0, "{}{}", daemon.stdout, daemon.stderr);

        let pinned = home.pinned().display().to_string();
        let npm = canonical(cargo()).display().to_string();
        let record = |checkout: &Checkout| {
            let root = checkout.root.display().to_string();
            fs::read_dir(home.state("prompt-hooks"))
                .unwrap()
                .map(|entry| entry.unwrap().path().join("claude.json"))
                .find(|file| fs::read_to_string(file).unwrap().contains(&root))
                .unwrap()
        };
        let setup = home.state("daemon/setup.json");
        let job = home.path.join("scheduled-job");
        let files = [
            checkout.root.join(CLAUDE_FILE),
            record(&checkout),
            setup,
            job,
            record(&gone),
        ];
        assert!(hook_command(&checkout)
            .starts_with(&format!("'{pinned}' --thencee-prompt-hook claude ")));
        for file in &files {
            assert!(
                fs::read_to_string(file).unwrap().contains(&pinned),
                "{file:?}"
            );
        }
        let ready = fire(&home, &checkout, &hook_command(&checkout));
        assert!(ready.status.success(), "{ready:?}");
        assert_eq!(
            serde_json::from_slice::<Value>(&ready.stdout).unwrap(),
            json!({})
        );

        // What an earlier thencee set up: npm's own copy.
        for file in files.iter().chain([&gone.root.join(CLAUDE_FILE)]) {
            let text = fs::read_to_string(file).unwrap();
            fs::write(file, text.replace(&pinned, &npm)).unwrap();
        }
        fs::remove_dir_all(&gone.root).unwrap();
        let moved = home.run(&home.path, &["install", "--json"]);
        assert_eq!(moved.code, 0, "{}{}", moved.stdout, moved.stderr);
        let json = moved.json();
        assert_eq!(json["change"], Value::Null);
        assert_eq!(json["daemon"], "moved");
        assert_eq!(json["hooks"][0]["provider"], "claude");
        assert_eq!(
            json["hooks"][0]["checkout"],
            checkout.root.display().to_string()
        );
        assert_eq!(json["hooks"][0]["error"], Value::Null);
        // The deleted checkout's hook can't run, so it has nothing to move.
        assert_eq!(json["hooks"].as_array().unwrap().len(), 1);
        assert!(fs::read_to_string(&files[4]).unwrap().contains(&npm));
        // The hook's record keeps the command it replaced, so an interrupted
        // move can still tell what it owns.
        for file in [&files[0], &files[2], &files[3]] {
            let text = fs::read_to_string(file).unwrap();
            assert!(
                text.contains(&pinned) && !text.contains(&npm),
                "{file:?}: {text}"
            );
        }
        let registration: Value =
            serde_json::from_str(&fs::read_to_string(&files[1]).unwrap()).unwrap();
        assert_eq!(registration["executable"], pinned.as_str());
        assert_eq!(
            home.read_state("daemon/setup.json")["binary"],
            pinned.as_str()
        );
        let command = hook_command(&checkout);
        let fired = fire(&home, &checkout, &command);
        assert!(fired.status.success(), "{fired:?}");
        assert_eq!(
            serde_json::from_slice::<Value>(&fired.stdout).unwrap(),
            json!({})
        );
        // Nothing left to move.
        let again = home.run(&home.path, &["install", "--json"]);
        assert_eq!(again.json()["hooks"], json!([]));
        assert_eq!(again.json()["daemon"], "current");

        // Without the pinned copy, a hook fails open: it adds no context and
        // exits with neither 0 nor 2, which Claude Code and Codex log as a
        // hook error without blocking the prompt. The log names the copy.
        let removed = home.run(&home.path, &["uninstall", "--json"]);
        assert_eq!(removed.json()["daemon"], true);
        assert_eq!(removed.json()["hooks"][0]["provider"], "claude");
        let text = home.run(&home.path, &["uninstall"]);
        assert!(
            text.stdout.starts_with("Nothing is pinned"),
            "{}",
            text.stdout
        );
        let missing = fire(&home, &checkout, &command);
        assert!(!matches!(missing.status.code(), Some(0 | 2)), "{missing:?}");
        assert!(missing.stdout.is_empty(), "{missing:?}");
        assert!(
            String::from_utf8_lossy(&missing.stderr).contains(&pinned),
            "{missing:?}"
        );

        // Installing again brings the hook back as it was.
        assert_eq!(home.run(&home.path, &["install"]).code, 0);
        let restored = fire(&home, &checkout, &command);
        assert!(restored.status.success(), "{restored:?}");
        let text = home.run(&home.path, &["uninstall"]);
        assert_eq!(
            text.stdout,
            format!(
                "Removed the pinned thencee and {}.\n\
                 These ran it, and can't start until you run thencee install again:\n  \
                 background sync, which thencee daemon uninstall removes\n  \
                 the claude prompt hook in {}, which thencee hook remove claude there removes\n",
                home.state("bin").display(),
                checkout.root.display()
            )
        );
    }
}
