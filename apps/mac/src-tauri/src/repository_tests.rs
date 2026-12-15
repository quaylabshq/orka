use super::*;
use crate::repositories::{repository_command, Context};

#[test]
fn recovery_reuses_an_attached_checkout_with_the_original_field_filled() {
    let f = Fixture::new();
    let origin = "https://github.com/example/desktop.git";
    let service = "https://selected.example";
    let id = f.project["id"].as_str().unwrap();
    let user = db::get(&f.db, "user").unwrap();
    db::set(&f.db, "config", &json!({"apiUrl":service})).unwrap();
    let root = f.root.canonicalize().unwrap();
    let stale = f._home.path().join("stale");
    fs::create_dir(&stale).unwrap();
    let stale = stale.canonicalize().unwrap();
    for args in [
        vec!["init", "--quiet"],
        vec!["remote", "add", "origin", origin],
    ] {
        assert!(std::process::Command::new("git")
            .current_dir(&root)
            .args(args)
            .status()
            .unwrap()
            .success());
    }
    for args in [
        vec!["init", "--quiet"],
        vec![
            "remote",
            "add",
            "origin",
            "https://github.com/example/private",
        ],
    ] {
        assert!(std::process::Command::new("git")
            .current_dir(&stale)
            .args(args)
            .status()
            .unwrap()
            .success());
    }
    let pin = crate::onboarding::discovery::key_for_remote(origin).unwrap();
    let project = json!({
        "id":id, "role":"owner", "sources":[
            {"id":"legacy","name":"desktop","remoteKey":pin,"path":stale},
            {"id":"different","name":"other","remoteKey":"unrelated"},
            {"id":"linked","name":"desktop-public","remoteKey":pin,"path":root,
             "folderIdentity":indexer::folder_identity(&root).unwrap(),
             "repository":{"id":"123","fullName":"example/desktop","cloneUrl":origin}}
        ]
    });
    let db = db::open_at(&db::profile_path(user.as_str().unwrap(), service).unwrap()).unwrap();
    db::upsert(&db, "projects", id, id, &project).unwrap();
    let context: Context = serde_json::from_value(json!({"user":user,"service":service})).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let input =
        json!({"projectId":id,"sourceId":"legacy","path":root,"previousRemote":"previous/desktop"});
    let reply = runtime
        .block_on(repository_command(
            "verify-source-folder".into(),
            input.clone(),
            context.clone(),
        ))
        .unwrap();
    assert_eq!(
        reply,
        json!({"state":"verified","alreadyConnected":{"id":"linked","name":"desktop-public","path":root}})
    );
    let mut default_check = input.clone();
    default_check["path"] = json!(stale);
    let reply = runtime
        .block_on(repository_command(
            "verify-source-folder".into(),
            default_check,
            context.clone(),
        ))
        .unwrap();
    assert_eq!(reply["alreadyConnected"]["path"], json!(root));

    let mut unrelated = input.clone();
    unrelated["sourceId"] = json!("different");
    let reply = runtime
        .block_on(repository_command(
            "verify-source-folder".into(),
            unrelated,
            context.clone(),
        ))
        .unwrap();
    assert_eq!(reply["state"], "different");
    assert!(reply["alreadyConnected"].is_null());
    assert_eq!(crate::governance::project(&db, id).unwrap(), project);

    assert!(std::process::Command::new("git")
        .current_dir(&root)
        .args([
            "remote",
            "set-url",
            "origin",
            "https://github.com/example/other"
        ])
        .status()
        .unwrap()
        .success());
    let reply = runtime
        .block_on(repository_command(
            "verify-source-folder".into(),
            input,
            context,
        ))
        .unwrap();
    assert_eq!(reply["state"], "different");
    assert!(reply["alreadyConnected"].is_null());
}

#[test]
fn repository_commands_reject_stale_context_and_never_expose_clone_credentials() {
    let f = Fixture::new();
    let user = db::get(&f.db, "user").unwrap();
    db::set(
        &f.db,
        "config",
        &json!({"apiUrl":"https://selected.example"}),
    )
    .unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let wrong: Context =
        serde_json::from_value(json!({"user":user,"service":"https://other.example"})).unwrap();
    assert!(runtime
        .block_on(repository_command("jobs".into(), json!({}), wrong))
        .unwrap_err()
        .contains("Account or service changed"));
    let context: Context =
        serde_json::from_value(json!({"user":user,"service":"https://selected.example"})).unwrap();
    assert_eq!(
        runtime
            .block_on(repository_command(
                "clone-credentials".into(),
                json!({}),
                context.clone()
            ))
            .unwrap_err(),
        "Unknown repository operation"
    );
    assert!(runtime
        .block_on(repository_command(
            "open-github".into(),
            json!({"url":"file:///private/data"}),
            context
        ))
        .is_err());
}

#[test]
fn interrupted_jobs_are_recoverable_and_service_scoped() {
    let f = Fixture::new();
    let user = db::get(&f.db, "user").unwrap();
    db::set(
        &f.db,
        "config",
        &json!({"apiUrl":"https://selected.example"}),
    )
    .unwrap();
    db::profile(user.as_str().unwrap()).unwrap();
    let account = db::open().unwrap();
    db::set(&account, "user", &user).unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    db::set(
        &account,
        &format!("repository-job:{id}"),
        &json!({"id":id,"state":"cloning","destination":f.root,"createdAt":db::now()}),
    )
    .unwrap();
    let context: Context =
        serde_json::from_value(json!({"user":user,"service":"https://selected.example"})).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let jobs = runtime
        .block_on(repository_command(
            "jobs".into(),
            json!({}),
            context.clone(),
        ))
        .unwrap();
    assert_eq!(jobs[0]["state"], "interrupted");
    assert!(f.root.exists(), "Recovery must not delete user directories");
    assert!(runtime
        .block_on(repository_command(
            "retry-connect".into(),
            json!({"id":uuid::Uuid::new_v4().to_string()}),
            context
        ))
        .is_err());
}

fn add_remote(root: &Path, name: &str, url: &str) {
    for args in [vec!["init", "--quiet"], vec!["remote", "add", name, url]] {
        assert!(std::process::Command::new("git")
            .current_dir(root)
            .args(args)
            .status()
            .unwrap()
            .success());
    }
}

#[test]
fn folders_without_a_github_remote_are_located_and_connected_on_this_mac() {
    let f = Fixture::new();
    let service = "https://selected.example";
    let id = f.project["id"].as_str().unwrap();
    let user = db::get(&f.db, "user").unwrap();
    db::set(&f.db, "config", &json!({"apiUrl":service})).unwrap();
    let folder = |name: &str| {
        let root = f._home.path().join(name);
        fs::create_dir(&root).unwrap();
        root.canonicalize().unwrap()
    };
    let (gitlab, other, notes) = (folder("gitlab"), folder("other"), folder("notes"));
    let origin = "git@gitlab.com:example/desktop.git";
    add_remote(&gitlab, "origin", origin);
    add_remote(&other, "origin", "https://gitlab.com/example/other.git");
    let github = "https://github.com/example/linked.git";
    let key = |url| crate::onboarding::discovery::key_for_remote(url).unwrap();
    let project = json!({"id":id,"role":"owner","sources":[
        {"id":"gitlab","name":"desktop","remoteKey":key(origin),"path":null},
        {"id":"plain","name":"notes","path":null},
        {"id":"linked","name":"linked","remoteKey":key(github),"path":null,
         "repository":{"id":"123","fullName":"example/linked","cloneUrl":github}}
    ]});
    db::profile(user.as_str().unwrap()).unwrap();
    let db = db::open().unwrap();
    db::set(&db, "user", &user).unwrap();
    db::upsert(&db, "projects", id, id, &project).unwrap();
    let context: Context = serde_json::from_value(json!({"user":user,"service":service})).unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let run = |action: &str, source: &str, root: &Path| {
        runtime.block_on(repository_command(
            action.into(),
            json!({"projectId":id,"sourceId":source,"path":root}),
            context.clone(),
        ))
    };
    let state = |source: &str, root: &Path| {
        run("verify-source-folder", source, root).unwrap()["state"].clone()
    };

    assert_eq!(state("gitlab", &gitlab), "verified");
    assert_eq!(state("plain", &notes), "verified");
    assert_eq!(
        run("verify-source-folder", "plain", &gitlab).unwrap()["matchingSource"]["id"],
        "gitlab"
    );
    assert_eq!(state("gitlab", &other), "different");
    assert_eq!(state("gitlab", &notes), "different");
    assert_eq!(state("linked", &other), "different");
    assert_eq!(state("linked", &notes), "different");
    assert_eq!(
        runtime
            .block_on(repository_command(
                "verify-source-folder".into(),
                json!({"projectId":id,"sourceId":"gitlab","path":gitlab,"previousRemote":"example/old"}),
                context.clone(),
            ))
            .unwrap()["state"],
        "different"
    );
    assert_eq!(crate::governance::project(&db, id).unwrap(), project);

    for (index, source, root) in [(0, "gitlab", &gitlab), (1, "plain", &notes)] {
        run("connect-source-folder", source, root).unwrap();
        let saved = crate::governance::project(&db, id).unwrap();
        assert_eq!(saved["sources"][index]["path"], json!(root));
    }
    let nested = notes.join("nested");
    fs::create_dir(&nested).unwrap();
    let covered = run("verify-source-folder", "plain", &nested).unwrap();
    assert_eq!(covered["state"], "different");
    assert!(covered["message"].is_string());
    assert_eq!(state("plain", &f.root), "different");
    let moved = f._home.path().join("moved-notes");
    fs::rename(&notes, &moved).unwrap();
    assert_eq!(state("plain", &moved), "verified");
}
