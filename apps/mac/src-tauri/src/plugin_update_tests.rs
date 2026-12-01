use super::*;
use serde_json::json;
use std::os::unix::fs::{symlink, PermissionsExt};

fn put(path: &Path, value: Value) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
}

fn fixture(root: &Path, version: &str) {
    put(
        &root.join(CATALOGS[0]),
        json!({
            "name": MARKETPLACE,
            "plugins": [
                {"name": "orka", "version": version, "source": "./plugins/orka"},
                {"name": "another-plugin", "source": "./plugins/another"}
            ]
        }),
    );
    let source = root.join(PLUGIN_PATH);
    for manifest in [CODEX_MANIFEST, CLAUDE_MANIFEST] {
        put(
            &source.join(manifest),
            json!({"name": "orka", "version": version}),
        );
    }
    put(
        &source.join(".mcp.json"),
        json!({"mcpServers": {"orka": {"command": LEGACY_BRIDGE, "args": ["--orka-plugin"]}}}),
    );
    fs::write(source.join("obsolete.txt"), "only in the old package").unwrap();
}

fn cli(directory: &Path, root: &Path, tool: Tool, enabled: bool, bundled: &Version) -> Assistant {
    fs::create_dir_all(directory).unwrap();
    let source = root.join(PLUGIN_PATH);
    for (file, version) in [("old", Version::new(0, 3, 0)), ("new", bundled.clone())] {
        let output = match tool {
            Tool::Codex => json!({"installed": [{
                "pluginId": PLUGIN_ID, "version": version.to_string(), "enabled": enabled,
                "source": {"source": "local", "path": source}
            }]}),
            Tool::Claude => json!([{
                "id": PLUGIN_ID, "version": version.to_string(), "enabled": enabled,
                "scope": "user", "readFromFolder": source
            }]),
            Tool::Pi => unreachable!(),
        };
        put(&directory.join(file), output);
    }
    let marketplace = match tool {
        Tool::Codex => json!({"marketplaces": [{
            "name": MARKETPLACE, "root": root,
            "marketplaceSource": {"sourceType": "local", "source": root}
        }]}),
        Tool::Claude => json!([{
            "name": MARKETPLACE, "source": "directory", "path": root, "installLocation": root
        }]),
        Tool::Pi => unreachable!(),
    };
    put(&directory.join("marketplace"), marketplace);
    fs::copy(directory.join("old"), directory.join("installed")).unwrap();
    let update = match tool {
        Tool::Codex => "plugin add orka@orka-production --json",
        Tool::Claude => "plugin update orka@orka-production --scope user --json",
        Tool::Pi => unreachable!(),
    };
    let script = format!(
        r#"#!/bin/sh
cd "$(/usr/bin/dirname "$0")" || exit 1
case "$*" in
  "plugin list --marketplace orka-production --json"|"plugin list --json") /bin/cat installed ;;
  "plugin marketplace list --json") /bin/cat marketplace ;;
  "{update}")
    printf '%s\n' "$*" >> calls
    if [ ! -f fail ]; then /bin/cp new installed; fi
    printf '{{}}\n'
    ;;
  *) exit 2 ;;
esac
"#
    );
    let path = directory.join("assistant-cli");
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).unwrap();
    Assistant {
        tool,
        binary: Some(path),
    }
}

#[test]
fn applies_complete_package_and_retries_only_the_failed_host() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("marketplace");
    fixture(&root, "0.3.0");
    let original_catalog = fs::read(root.join(CATALOGS[0])).unwrap();
    let (_, version) = bundle().unwrap();
    let codex = tmp.path().join("codex");
    let claude = tmp.path().join("claude");
    let assistants = [
        cli(&codex, &root, Tool::Codex, true, &version),
        cli(&claude, &root, Tool::Claude, false, &version),
    ];
    fs::write(claude.join("fail"), "").unwrap();
    let status = check_or_update(&root, &assistants, false).unwrap();
    assert_eq!(
        status.hosts.each_ref().map(|host| host.status),
        [Status::UpdateAvailable; 2]
    );
    assert!(!codex.join("calls").exists());
    assert!(!claude.join("calls").exists());

    let result = check_or_update(&root, &assistants, true).unwrap();
    assert_eq!(
        result.hosts.each_ref().map(|host| host.status),
        [Status::Updated, Status::Error]
    );
    let source = root.join(PLUGIN_PATH);
    for manifest in [CODEX_MANIFEST, CLAUDE_MANIFEST] {
        assert_eq!(
            plugin_version(&json_file(&source.join(manifest)).unwrap()),
            Some(version.clone())
        );
    }
    assert!(source
        .join("skills/orka-project-context/SKILL.md")
        .is_file());
    assert!(!source.join("obsolete.txt").exists());
    assert_eq!(fs::read(root.join(CATALOGS[0])).unwrap(), original_catalog);
    // The new package uses the bundled resolver and still counts as standard.
    assert_eq!(local_source_version(&root), Some(version.clone()));
    let resolver = fs::metadata(source.join("libexec/orka-mcp")).unwrap();
    assert_eq!(resolver.permissions().mode() & 0o111, 0o111);

    fs::remove_file(claude.join("fail")).unwrap();
    let retry = check_or_update(&root, &assistants, true).unwrap();
    assert_eq!(
        retry.hosts.each_ref().map(|host| host.status),
        [Status::UpToDate, Status::Updated]
    );
    assert_eq!(
        fs::read_to_string(codex.join("calls"))
            .unwrap()
            .lines()
            .count(),
        1
    );
    assert_eq!(
        fs::read_to_string(claude.join("calls"))
            .unwrap()
            .lines()
            .count(),
        2
    );
}

#[test]
fn skips_disabled_codex_and_custom_claude_marketplace() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("marketplace");
    fixture(&root, "0.3.0");
    let (_, version) = bundle().unwrap();
    let codex = tmp.path().join("codex");
    let claude = tmp.path().join("claude");
    let assistants = [
        cli(&codex, &root, Tool::Codex, false, &version),
        cli(&claude, &root, Tool::Claude, true, &version),
    ];
    put(
        &claude.join("marketplace"),
        json!([{"name": MARKETPLACE, "source": "github", "path": root}]),
    );
    let result = check_or_update(&root, &assistants, true).unwrap();
    assert_eq!(
        result.hosts.each_ref().map(|host| host.status),
        [Status::Disabled, Status::ManagedElsewhere]
    );
    assert!(!codex.join("calls").exists());
    assert!(!claude.join("calls").exists());
    assert!(root.join(PLUGIN_PATH).join("obsolete.txt").is_file());
}

#[test]
fn refuses_newer_symlinked_or_overridden_plugin_sources() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("marketplace");
    let (_, version) = bundle().unwrap();
    fixture(&root, "42.0.0");
    let codex = temp.path().join("codex");
    let claude = temp.path().join("claude");
    let assistants = [
        cli(&codex, &root, Tool::Codex, true, &version),
        cli(&claude, &root, Tool::Claude, true, &version),
    ];
    fs::copy(codex.join("new"), codex.join("installed")).unwrap();
    let result = check_or_update(&root, &assistants, true).unwrap();
    assert_eq!(
        result.hosts.each_ref().map(|host| host.status),
        [Status::UpToDate, Status::ManagedElsewhere]
    );
    assert!(!codex.join("calls").exists());
    assert!(!claude.join("calls").exists());
    assert_eq!(local_source_version(&root), Some(Version::new(42, 0, 0)));

    fixture(&root, "0.3.0");
    assert_eq!(local_source_version(&root), Some(Version::new(0, 3, 0)));
    let source = root.join(PLUGIN_PATH);
    let external = temp.path().join("elsewhere");
    fs::rename(&source, &external).unwrap();
    symlink(&external, &source).unwrap();
    assert!(local_source_version(&root).is_none());
    fs::remove_file(&source).unwrap();
    fs::rename(&external, source).unwrap();

    put(
        &root.join(CATALOGS[0]),
        json!({
            "name": MARKETPLACE,
            "plugins": [{"name": "orka", "source": "./plugins/orka", "mcpServers": {}}]
        }),
    );
    assert!(local_source_version(&root).is_none());
}

#[test]
fn recognizes_only_standard_resolver_configs() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("marketplace");
    fixture(&root, "0.3.4");
    let source = root.join(PLUGIN_PATH);
    let server = |command: &str, args: Value| json!({"mcpServers": {"orka": {"command": command, "args": args}}});
    let mut codex_mcp = server("./libexec/orka-mcp", json!(["--orka-plugin"]));
    codex_mcp["mcpServers"]["orka"]["cwd"] = json!(".");
    // Without forwarded env vars the Codex config is not the standard one.
    put(&source.join(CODEX_MCP), codex_mcp.clone());
    put(
        &source.join(CODEX_MANIFEST),
        json!({"name": "orka", "version": "0.3.4", "mcpServers": CODEX_MCP}),
    );
    put(
        &source.join(".mcp.json"),
        server(CLAUDE_BRIDGE, json!(["--orka-plugin"])),
    );
    assert!(local_source_version(&root).is_none());
    codex_mcp["mcpServers"]["orka"]["env_vars"] = json!(["ORKA_PLUGIN_BIN", "ORKA_PROFILE"]);
    put(
        &source.join(".mcp.json"),
        server(CLAUDE_BRIDGE, json!(["--orka-plugin"])),
    );
    put(&source.join(CODEX_MCP), codex_mcp.clone());
    // Legacy manifests point Codex at .mcp.json; the new resolver needs its own file.
    put(
        &source.join(CODEX_MANIFEST),
        json!({"name": "orka", "version": "0.3.4", "mcpServers": "./.mcp.json"}),
    );
    assert!(local_source_version(&root).is_none());
    put(
        &source.join(CODEX_MANIFEST),
        json!({"name": "orka", "version": "0.3.4", "mcpServers": CODEX_MCP}),
    );
    assert_eq!(local_source_version(&root), Some(Version::new(0, 3, 4)));

    let profile = json!(["--orka-plugin", "--profile", "demo"]);
    put(
        &source.join(".mcp.json"),
        server(CLAUDE_BRIDGE, profile.clone()),
    );
    assert!(local_source_version(&root).is_none());
    put(
        &source.join(".mcp.json"),
        server(CLAUDE_BRIDGE, json!(["--orka-plugin"])),
    );
    codex_mcp["mcpServers"]["orka"]["args"] = profile;
    put(&source.join(CODEX_MCP), codex_mcp);
    assert!(local_source_version(&root).is_none());
    put(
        &source.join(".mcp.json"),
        server(
            "/tmp/Orka.app/Contents/MacOS/orka-desktop",
            json!(["--orka-plugin"]),
        ),
    );
    assert!(local_source_version(&root).is_none());
}

#[test]
fn records_bridge_path_per_profile_without_following_symlinks() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let state = home.join("Library/Application Support/com.orka.v1");
    let app = Path::new("/Somewhere Else/Orka.app/Contents/MacOS/portable-workspace-mac");
    write_bridge(home, "default", app).unwrap();
    let record = state.join("plugin-bridge");
    assert_eq!(
        fs::read_to_string(&record).unwrap(),
        format!("{}\n", app.display())
    );
    assert_eq!(
        fs::metadata(&record).unwrap().permissions().mode() & 0o777,
        0o600
    );
    write_bridge(home, "demo", app).unwrap();
    assert!(state.join("profiles/demo/plugin-bridge").is_file());
    assert!(!home.join("orka").exists());

    for bad in ["relative/portable-workspace-mac", "/tmp/Orka\n/bin"] {
        assert!(write_bridge(home, "default", Path::new(bad)).is_err());
    }
    assert_eq!(
        fs::read_to_string(&record).unwrap(),
        format!("{}\n", app.display())
    );

    // A symlinked target is replaced, never written through.
    let outside = home.join("outside");
    fs::write(&outside, "keep").unwrap();
    fs::remove_file(&record).unwrap();
    symlink(&outside, &record).unwrap();
    write_bridge(home, "default", app).unwrap();
    assert!(fs::symlink_metadata(&record).unwrap().is_file());
    assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");

    // A symlinked profile directory is refused.
    let elsewhere = home.join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    symlink(&elsewhere, state.join("profiles/linked")).unwrap();
    assert!(write_bridge(home, "linked", app).is_err());
    assert!(!elsewhere.join("plugin-bridge").exists());
}

#[test]
fn records_only_packaged_app_bridges() {
    for path in [
        "/Applications/Orka.app/Contents/MacOS/portable-workspace-mac",
        "/Users/me/Tools/Orka Beta.app/Contents/MacOS/orka-desktop",
        "/Users/me/Previous/Orka.app/Contents/MacOS/portable-workspace-mac",
    ] {
        assert!(recordable_bridge(Path::new(path)), "{path}");
    }
    for path in [
        "Orka.app/Contents/MacOS/portable-workspace-mac",
        "/Users/me/orka/apps/mac/src-tauri/target/debug/portable-workspace-mac",
        "/Applications/Orka.app/Contents/MacOS/other",
        "/Applications/Orka.app/Contents/Resources/portable-workspace-mac",
        "/Volumes/Orka/Orka.app/Contents/MacOS/portable-workspace-mac",
        "/private/var/folders/x/T/AppTranslocation/ABC/d/Orka.app/Contents/MacOS/portable-workspace-mac",
        "/Users/me/Library/Application Support/com.orka.updates/x/Orka.app/Contents/MacOS/portable-workspace-mac",
        "/Users/me/Library/Application Support/com.orka.updates/x/Previous/Orka.app/Contents/MacOS/portable-workspace-mac",
        "/Applications/../tmp/Orka.app/Contents/MacOS/portable-workspace-mac",
        "/Applications/.app/Contents/MacOS/portable-workspace-mac",
    ] {
        assert!(!recordable_bridge(Path::new(path)), "{path}");
    }
}
