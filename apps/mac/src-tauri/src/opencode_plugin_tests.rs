use super::*;
use serde_json::json;
use std::os::unix::fs::{symlink, PermissionsExt};

const ORKA: &str = "/Applications/Orka.app/Contents/MacOS/portable-workspace-mac";
const SKILLS: [&str; 5] = [
    "orka-claude-handoff",
    "orka-operate",
    "orka-project-context",
    "orka-share-selected",
    "orka-team-sessions",
];

struct Setup {
    _home: tempfile::TempDir,
    config: PathBuf,
    cli: PathBuf,
    calls: PathBuf,
}

/// A temporary OpenCode configuration folder and a CLI that records each
/// call and, like OpenCode's `mcp add --global`, writes the server entry.
fn setup() -> Setup {
    let home = tempfile::tempdir().unwrap();
    let base = home.path().canonicalize().unwrap();
    let config = base.join("xdg/opencode");
    let cli = base.join("bin/opencode");
    let calls = base.join("calls");
    fs::create_dir_all(cli.parent().unwrap()).unwrap();
    fs::write(
        &cli,
        format!(
            r#"#!/bin/sh
printf '%s|%s\n' "$XDG_CONFIG_HOME" "$*" >> '{}'
[ "$1 $2 $3 $4 $5" = "mcp add --global orka --" ] || exit 2
shift 5
mkdir -p "$XDG_CONFIG_HOME/opencode"
parts=""
for part in "$@"; do parts="$parts${{parts:+,}}\"$part\""; done
printf '{{"mcp":{{"servers":{{"orka":{{"type":"local","command":[%s]}}}}}}}}' "$parts" > "$XDG_CONFIG_HOME/opencode/opencode.json"
"#,
            calls.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
    Setup {
        _home: home,
        config,
        cli,
        calls,
    }
}

impl Setup {
    fn opencode(&self, command: &str) -> OpenCode {
        OpenCode::new(
            Some(self.cli.clone()),
            false,
            self.config.clone(),
            command,
            "default",
        )
        .unwrap()
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(&self.calls)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn sidecar(&self) -> Value {
        serde_json::from_slice(&fs::read(self.config.join(SIDECAR)).unwrap()).unwrap()
    }
}

fn bundled(path: &str) -> Vec<u8> {
    let (mut archive, _) = super::super::bundle().unwrap();
    let mut bytes = Vec::new();
    archive
        .by_name(path)
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    bytes
}

fn version() -> String {
    super::super::bundle().unwrap().1.to_string()
}

#[test]
fn install_writes_the_plugin_skills_and_sidecar_and_registers_once() {
    let s = setup();
    let opencode = s.opencode(ORKA);
    assert_eq!(opencode.inspect(None).status, Status::NotInstalled);
    let installed = opencode.install(None);
    assert_eq!(installed.status, Status::Installed);
    assert_eq!(installed.installed_version, Some(version()));
    assert_eq!(
        fs::read(s.config.join("plugins/orka/index.ts")).unwrap(),
        bundled("orka/opencode/index.ts")
    );
    for skill in SKILLS {
        assert_eq!(
            fs::read(s.config.join(format!("skills/{skill}/SKILL.md"))).unwrap(),
            bundled(&format!("orka/skills/{skill}/SKILL.md")),
        );
    }
    let sidecar = s.sidecar();
    assert_eq!(sidecar["command"], ORKA);
    assert_eq!(sidecar["profile"], "default");
    assert_eq!(sidecar["version"], version());
    assert_eq!(sidecar["connector"], json!([ORKA, "--orka-plugin"]));
    assert_eq!(sidecar["files"].as_object().unwrap().len(), 6);
    assert_eq!(
        sidecar["files"]["plugins/orka/index.ts"],
        db::digest(&bundled("orka/opencode/index.ts"))
    );
    assert_eq!(
        s.calls(),
        [format!(
            "{}|mcp add --global orka -- {ORKA} --orka-plugin",
            s.config.parent().unwrap().display()
        )]
    );

    // Running it again changes nothing and doesn't call OpenCode.
    let config = fs::read(s.config.join("opencode.json")).unwrap();
    assert_eq!(opencode.inspect(None).status, Status::UpToDate);
    assert_eq!(opencode.install(None).status, Status::UpToDate);
    assert_eq!(
        opencode.check_or_update(true, None).status,
        Status::UpToDate
    );
    assert_eq!(s.calls().len(), 1);
    assert_eq!(fs::read(s.config.join("opencode.json")).unwrap(), config);
}

#[test]
fn an_existing_orka_connector_is_kept_and_the_config_is_never_written() {
    for config in [
        "// Mine\n{\n  \"mcp\": {\n    \"servers\": {\n      \"other\": {\"type\": \"local\", \"command\": [\"/bin/echo\", \"a // b\"],},\n      \"orka\": {\"type\": \"local\", \"command\": [\"/elsewhere/orka\", \"--orka-plugin\"]},\n    },\n  },\n  /* \"mcp\" */\n}\n",
        // OpenCode 1.x wrote servers directly under `mcp`.
        "{\"mcp\": {\"orka\": {\"type\": \"remote\", \"url\": \"https://example.invalid/mcp\"}}}",
    ] {
        let s = setup();
        fs::create_dir_all(&s.config).unwrap();
        fs::write(s.config.join("opencode.jsonc"), config).unwrap();
        let opencode = s.opencode(ORKA);
        assert_eq!(opencode.install(None).status, Status::Installed);
        assert!(s.calls().is_empty());
        assert_eq!(
            fs::read_to_string(s.config.join("opencode.jsonc")).unwrap(),
            config
        );
        assert!(!s.config.join("opencode.json").exists());
        assert!(s.sidecar().get("connector").is_none());
        assert_eq!(opencode.check_or_update(true, None).status, Status::UpToDate);
        assert!(s.calls().is_empty());
    }
}

#[test]
fn update_refreshes_an_older_setup_and_a_moved_app() {
    let s = setup();
    let opencode = s.opencode(ORKA);
    opencode.install(None);
    let plugin = s.config.join("plugins/orka/index.ts");
    let retired = s.config.join("skills/orka-retired/SKILL.md");
    fs::create_dir_all(retired.parent().unwrap()).unwrap();
    fs::write(&retired, "retired").unwrap();
    fs::write(&plugin, "// an older plugin").unwrap();
    let mut sidecar = s.sidecar();
    sidecar["version"] = json!("0.3.0");
    sidecar["files"]["plugins/orka/index.ts"] = json!(db::digest(b"// an older plugin"));
    sidecar["files"]["skills/orka-retired/SKILL.md"] = json!(db::digest(b"retired"));
    fs::write(s.config.join(SIDECAR), sidecar.to_string()).unwrap();

    let before = opencode.inspect(None);
    assert_eq!(before.status, Status::UpdateAvailable);
    assert_eq!(before.installed_version.as_deref(), Some("0.3.0"));
    assert_eq!(
        opencode.check_or_update(false, None).status,
        Status::UpdateAvailable
    );
    assert_eq!(
        opencode
            .check_or_update(true, Some(Status::AppLocationRequired))
            .status,
        Status::AppLocationRequired
    );
    assert_eq!(fs::read_to_string(&plugin).unwrap(), "// an older plugin");
    let updated = opencode.check_or_update(true, None);
    assert_eq!(updated.status, Status::Updated);
    assert_eq!(updated.installed_version, Some(version()));
    assert_eq!(
        fs::read(&plugin).unwrap(),
        bundled("orka/opencode/index.ts")
    );
    assert!(!s.config.join("skills/orka-retired").exists());
    assert_eq!(s.calls().len(), 1);

    // Orka moved: the sidecar and the connector Orka registered follow it.
    let moved =
        s.opencode("/Users/someone/Applications/Orka.app/Contents/MacOS/portable-workspace-mac");
    assert_eq!(moved.inspect(None).status, Status::UpdateAvailable);
    assert_eq!(moved.check_or_update(true, None).status, Status::Updated);
    assert_eq!(s.calls().len(), 2);
    assert!(s.calls()[1].ends_with(
        "mcp add --global orka -- /Users/someone/Applications/Orka.app/Contents/MacOS/portable-workspace-mac --orka-plugin"
    ));
    assert_eq!(s.sidecar()["command"], moved.command);
    assert_eq!(moved.inspect(None).status, Status::UpToDate);
}

#[test]
fn a_newer_setup_is_not_downgraded() {
    let s = setup();
    let opencode = s.opencode(ORKA);
    opencode.install(None);
    let mut sidecar = s.sidecar();
    sidecar["version"] = json!("99.0.0");
    fs::write(s.config.join(SIDECAR), sidecar.to_string()).unwrap();
    let status = opencode.check_or_update(true, None);
    assert_eq!(status.status, Status::UpToDate);
    assert_eq!(status.installed_version.as_deref(), Some("99.0.0"));
    assert_eq!(s.sidecar()["version"], "99.0.0");
}

#[test]
fn install_reports_why_it_cannot_run_without_writing() {
    let s = setup();
    let blocked = s.opencode(ORKA).install(Some(Status::AppLocationRequired));
    assert_eq!(blocked.status, Status::AppLocationRequired);
    let missing = OpenCode::new(None, false, s.config.clone(), ORKA, "default").unwrap();
    assert_eq!(missing.install(None).status, Status::Unavailable);
    let outdated = OpenCode::new(None, true, s.config.clone(), ORKA, "default").unwrap();
    assert_eq!(outdated.install(None).status, Status::HostUpdateRequired);
    assert!(!s.config.exists());
    assert!(s.calls().is_empty());
}

#[test]
fn install_never_replaces_files_orka_did_not_write() {
    let s = setup();
    let theirs = s.config.join("skills/orka-operate/SKILL.md");
    fs::create_dir_all(theirs.parent().unwrap()).unwrap();
    fs::write(&theirs, "someone else's skill").unwrap();
    let result = s.opencode(ORKA).install(None);
    assert_eq!(result.status, Status::InstallError);
    assert_eq!(fs::read_to_string(&theirs).unwrap(), "someone else's skill");
    assert!(!s.config.join("plugins").exists());
    assert!(s.calls().is_empty());

    // A linked plugin folder is not followed.
    let s = setup();
    let elsewhere = s.config.parent().unwrap().join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::create_dir_all(s.config.join("plugins")).unwrap();
    symlink(&elsewhere, s.config.join("plugins/orka")).unwrap();
    assert_eq!(s.opencode(ORKA).install(None).status, Status::InstallError);
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
}

#[test]
fn remove_deletes_only_unchanged_files_orka_wrote() {
    let s = setup();
    let opencode = s.opencode(ORKA);
    opencode.install(None);
    let config = fs::read(s.config.join("opencode.json")).unwrap();
    let notes = s.config.join("skills/orka-operate/notes.md");
    fs::write(&notes, "mine").unwrap();
    let edited = s.config.join("skills/orka-team-sessions/SKILL.md");
    fs::write(&edited, "edited").unwrap();
    let mine = s.config.join("skills/mine/SKILL.md");
    fs::create_dir_all(mine.parent().unwrap()).unwrap();
    fs::write(&mine, "mine").unwrap();
    let other = s.config.join("plugins/other.ts");
    fs::write(&other, "export default {}").unwrap();

    let removed = opencode.remove().unwrap();
    assert_eq!(removed.status, Status::NotInstalled);
    assert_eq!(removed.installed_version, None);
    assert!(!s.config.join("plugins/orka").exists());
    assert!(!s.config.join("skills/orka-project-context").exists());
    assert!(!s.config.join("skills/orka-operate/SKILL.md").exists());
    for kept in [&notes, &edited, &mine, &other] {
        assert!(kept.is_file(), "{}", kept.display());
    }
    // OpenCode has no command that removes a server, so the entry stays.
    assert_eq!(fs::read(s.config.join("opencode.json")).unwrap(), config);
    assert_eq!(opencode.remove().unwrap().status, Status::NotInstalled);
}

#[test]
fn the_config_folder_follows_xdg_config_home() {
    let home = Path::new("/Users/someone");
    assert_eq!(
        config_folder(home, Some("/custom".into())),
        Path::new("/custom/opencode")
    );
    for configured in [None, Some("".into()), Some("relative".into())] {
        assert_eq!(
            config_folder(home, configured),
            Path::new("/Users/someone/.config/opencode")
        );
    }
}

#[test]
fn jsonc_reads_comments_and_trailing_commas_outside_strings() {
    let value = jsonc(
        "\u{feff}// a\n{ \"a\": \"x // y /* z */\", /* b */ \"b\": [1, 2,], \"c\": \"q\\\"//\", }\n",
    )
    .unwrap();
    assert_eq!(
        value,
        json!({"a": "x // y /* z */", "b": [1, 2], "c": "q\"//"})
    );
    assert!(jsonc("{ \"a\": ").is_none());
}
