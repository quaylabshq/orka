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

mod transfer {
    use super::*;
    use crate::onboarding::discovery::key_for_remote;
    use crate::test_http::serve;
    use crate::tests::{
        knowledge_role_tests::{loopback, CATALOG_ROUTE},
        worktree_tests::{git, init},
    };

    const SOURCE: &str = "1d55cca3-9d23-4583-b287-49bf9e8d8132";
    const ORIGINAL: &str = "git@github.com:former/desktop.git";
    const CURRENT: &str = "https://github.com/team/renamed.git";
    const ACTION: &str = "POST /v2/github/action";
    type Exchange = (&'static str, Value, u16, Value);

    async fn finish(server: tokio::task::JoinHandle<()>) {
        tokio::time::timeout(std::time::Duration::from_secs(10), server)
            .await
            .expect("The service is still waiting for a repository request")
            .unwrap();
    }

    fn capabilities() -> Exchange {
        (
            "GET /v2/projects/capabilities",
            Value::Null,
            200,
            json!({"sourceRemoteKey":1, "sourceRepositoryRecovery":1}),
        )
    }

    fn verified() -> Value {
        json!({
            "state":"verified","remoteKey":key_for_remote(ORIGINAL),"bindingRevision":1,
            "repository":{"id":"42","fullName":"team/renamed","cloneUrl":CURRENT,
                "previousCloneUrls":["https://github.com/former/desktop.git"]}
        })
    }

    async fn moved_checkout(f: &mut Fixture, linked: bool) -> (tokio::net::TcpListener, Context) {
        let listener = loopback(f).await;
        f.db = db::open().unwrap();
        let context = serde_json::from_value(json!({
            "user": db::get(&f.db, "user").unwrap(),
            "service": db::get(&f.db, "config").unwrap()["apiUrl"],
        }))
        .unwrap();
        init(&f.root);
        git(&f.root, &["remote", "add", "origin", ORIGINAL]);
        let mut source = json!({"id":SOURCE,"name":"desktop","remoteKey":key_for_remote(ORIGINAL)});
        if linked {
            source["repository"] = json!({
                "id":"42","fullName":"former/desktop",
                "cloneUrl":"https://github.com/former/desktop.git"
            });
            source["repositoryRevision"] = json!(1);
        }
        let role = if linked { "member" } else { "owner" };
        f.project = json!({"id":f.project["id"],"name":"Team","role":role,"sources":[source]});
        let id = f.project["id"].as_str().unwrap();
        let mut saved = f.project.clone();
        saved["sources"][0]["path"] = json!(f.root);
        saved["sources"][0]["folderIdentity"] = json!(indexer::folder_identity(&f.root).unwrap());
        db::upsert(&f.db, "projects", id, id, &saved).unwrap();
        let queued = json!({
            "id":uuid::Uuid::new_v4().to_string(),"projectId":id,
            "resource":{"resourceId":uuid::Uuid::new_v4().to_string(),"sourceId":SOURCE}
        });
        f.db.execute(
            "INSERT INTO outbox VALUES(?,?,?,?,NULL)",
            rusqlite::params![
                queued["id"].as_str(),
                id,
                "/v2/sync/push",
                queued.to_string()
            ],
        )
        .unwrap();

        let moved = f.root.with_file_name("local copy");
        fs::rename(&f.root, &moved).unwrap();
        f.root = moved;
        git(&f.root, &["remote", "set-url", "origin", CURRENT]);
        if !linked {
            let log = f.root.join(".git/logs/HEAD");
            let entry = fs::read_to_string(&log).unwrap();
            let (prefix, _) = entry.split_once('\t').unwrap();
            fs::write(log, format!("{prefix}\tclone: from {ORIGINAL}\n")).unwrap();
        }
        (listener, context)
    }

    fn verify_request(id: &str) -> Value {
        json!({
            "action":"verify-source",
            "input":{"projectId":id,"sourceId":SOURCE,"remote":"team/renamed"}
        })
    }

    fn assert_connected(f: &Fixture) {
        let project = crate::governance::project(&f.db, f.project["id"].as_str().unwrap()).unwrap();
        assert_eq!(project["sources"].as_array().unwrap().len(), 1);
        let source = &project["sources"][0];
        assert_eq!(source["id"], SOURCE);
        assert_eq!(source["path"], json!(f.root));
        assert_eq!(source["repository"]["id"], "42");
        assert_eq!(source["repository"]["cloneUrl"], CURRENT);
        assert_eq!(source["repositoryRevision"], 1);
        assert_eq!(
            git(&f.root, &["remote", "get-url", "origin"]).trim(),
            CURRENT
        );
        assert_eq!(source["remoteKey"], json!(key_for_remote(ORIGINAL)));
        assert_eq!(
            source["verifiedRepositoryCheckout"]["remoteKey"],
            json!(key_for_remote(CURRENT))
        );
        assert_eq!(crate::sources::source_folder_state(source), "connected");
        for (_, path) in native::Hooks::FILES {
            assert!(f.root.join(path).is_file());
        }
    }

    fn identity_capabilities() -> Exchange {
        let mut caps = capabilities();
        caps.3["sourceRepositoryIdentity"] = json!(1);
        caps
    }

    #[tokio::test]
    async fn moved_legacy_folder_recovers_by_path_without_publishing_or_replacing_work() {
        let mut f = Fixture::new();
        let (listener, context) = moved_checkout(&mut f, false).await;
        let id = f.project["id"].as_str().unwrap();
        let queued = f.outbox();
        let mut check = verify_request(id);
        check["action"] = json!("identify-folder");
        check["input"]["previousRemote"] = json!("former/desktop");
        let mut remember = check.clone();
        remember["action"] = json!("remember-folder");
        remember["input"]["expectedRemoteKey"] = json!(key_for_remote(ORIGINAL));
        remember["input"]["expectedRevision"] = json!(0);
        remember["input"]["expectedRepositoryId"] = json!("42");
        let mut reply = json!({"state":"repairable","private":true,"bindingRevision":0,"remoteKey":key_for_remote(ORIGINAL),"repository":{"id":"42","fullName":"team/renamed"}});
        let proof = reply.clone();
        reply["state"] = json!("verified");
        reply["bindingRevision"] = json!(1);
        let server = tokio::spawn(serve(
            listener,
            vec![
                identity_capabilities(),
                (CATALOG_ROUTE, Value::Null, 200, json!([f.project])),
                (
                    ACTION,
                    json!({"action":"identify-source","input":{"projectId":id,"remote":"team/renamed"}}),
                    200,
                    json!({"state":"no-match"}),
                ),
                (ACTION, check, 200, proof),
                (ACTION, remember, 200, reply),
            ],
        ));
        let result = repository_command(
            "attach-folder".into(),
            json!({"projectId":id,"path":f.root}),
            context,
        )
        .await
        .unwrap();
        assert_eq!(result["state"], "connected", "{result}");
        finish(server).await;
        let project = crate::governance::project(&f.db, id).unwrap();
        assert_eq!(project["sources"].as_array().unwrap().len(), 1);
        let source = &project["sources"][0];
        assert_eq!(source["id"], SOURCE);
        assert!(source["repository"].is_null());
        assert_eq!(source["repositoryIdentity"], true);
        assert_eq!(source["path"], json!(f.root));
        assert_eq!(crate::sources::source_folder_state(source), "connected");
        assert_eq!(f.outbox(), queued);
    }

    #[tokio::test]
    async fn duplicate_checkout_does_not_replace_a_healthy_connection() {
        let mut f = Fixture::new();
        let (listener, context) = moved_checkout(&mut f, true).await;
        let id = f.project["id"].as_str().unwrap();
        let current = f.root.with_file_name("original");
        fs::create_dir_all(&current).unwrap();
        init(&current);
        git(&current, &["remote", "add", "origin", ORIGINAL]);
        git(&f.root, &["remote", "set-url", "origin", ORIGINAL]);
        let mut saved = f.project.clone();
        saved["sources"][0]["path"] = json!(current);
        saved["sources"][0]["folderIdentity"] = json!(indexer::folder_identity(&current).unwrap());
        db::upsert(&f.db, "projects", id, id, &saved).unwrap();
        let queued = f.outbox();
        let server = tokio::spawn(serve(
            listener,
            vec![
                identity_capabilities(),
                (CATALOG_ROUTE, Value::Null, 200, json!([f.project])),
            ],
        ));
        let result = repository_command(
            "attach-folder".into(),
            json!({"projectId":id,"path":f.root}),
            context,
        )
        .await
        .unwrap();
        assert_eq!(result["state"], "already-connected", "{result}");
        finish(server).await;
        assert_eq!(
            crate::governance::project(&f.db, id).unwrap()["sources"][0]["path"],
            json!(current)
        );
        assert_eq!(f.outbox(), queued);
    }

    #[tokio::test]
    async fn member_reconnects_a_transferred_checkout_after_one_transient_retry() {
        let mut f = Fixture::new();
        let (listener, context) = moved_checkout(&mut f, true).await;
        let id = f.project["id"].as_str().unwrap();
        let queued = f.outbox();
        let server = tokio::spawn(serve(
            listener,
            vec![
                capabilities(),
                (CATALOG_ROUTE, Value::Null, 200, json!([f.project])),
                (
                    ACTION,
                    verify_request(id),
                    200,
                    json!({"state":"unavailable","reason":"retry"}),
                ),
                (ACTION, verify_request(id), 200, verified()),
            ],
        ));
        repository_command(
            "connect-source-folder".into(),
            json!({"projectId":id,"sourceId":SOURCE,"path":f.root}),
            context,
        )
        .await
        .unwrap();
        finish(server).await;
        assert_connected(&f);
        assert_eq!(f.outbox(), queued);
    }

    #[tokio::test]
    async fn missing_github_access_waits_for_the_member_to_retry() {
        let mut f = Fixture::new();
        let (listener, context) = moved_checkout(&mut f, true).await;
        let id = f.project["id"].as_str().unwrap();
        let queued = f.outbox();
        let server = tokio::spawn(serve(
            listener,
            vec![
                capabilities(),
                (CATALOG_ROUTE, Value::Null, 200, json!([f.project])),
                (
                    ACTION,
                    verify_request(id),
                    200,
                    json!({"state":"unavailable","reason":"github-access"}),
                ),
                // A fresh attempt starts with capabilities. Repeating verification here fails.
                capabilities(),
                (CATALOG_ROUTE, Value::Null, 200, json!([f.project])),
                (ACTION, verify_request(id), 200, verified()),
            ],
        ));
        let input = json!({"projectId":id,"sourceId":SOURCE,"path":f.root});
        let error = repository_command(
            "connect-source-folder".into(),
            input.clone(),
            context.clone(),
        )
        .await
        .unwrap_err();
        assert!(
            error.contains("GitHub") && error.contains("access"),
            "{error}"
        );
        for (_, path) in native::Hooks::FILES {
            assert!(!f.root.join(path).exists());
        }
        repository_command("connect-source-folder".into(), input, context)
            .await
            .unwrap();
        finish(server).await;
        assert_connected(&f);
        assert_eq!(f.outbox(), queued);
    }

    #[tokio::test]
    async fn a_different_repository_never_replaces_the_saved_checkout() {
        let mut f = Fixture::new();
        let (listener, context) = moved_checkout(&mut f, true).await;
        let id = f.project["id"].as_str().unwrap();
        let queued = f.outbox();
        let original = crate::governance::project(&f.db, id).unwrap();
        let mut wrong_id = verified();
        wrong_id["repository"]["id"] = json!("99");
        let mut expected = Vec::new();
        for reply in [json!({"state":"different"}), wrong_id] {
            expected.extend([
                capabilities(),
                (CATALOG_ROUTE, Value::Null, 200, json!([f.project])),
                (ACTION, verify_request(id), 200, reply),
            ]);
        }
        let server = tokio::spawn(serve(listener, expected));
        for _ in 0..2 {
            repository_command(
                "connect-source-folder".into(),
                json!({"projectId":id,"sourceId":SOURCE,"path":f.root}),
                context.clone(),
            )
            .await
            .unwrap_err();
            let saved = crate::governance::project(&f.db, id).unwrap();
            let source = &saved["sources"][0];
            for key in ["path", "folderIdentity", "remoteKey", "repository"] {
                assert_eq!(source[key], original["sources"][0][key]);
            }
            assert_eq!(f.outbox(), queued);
            for (_, path) in native::Hooks::FILES {
                assert!(!f.root.join(path).exists());
            }
        }
        finish(server).await;
    }

    #[tokio::test]
    async fn a_clone_hint_that_conflicts_with_an_existing_link_offers_that_source() {
        let mut f = Fixture::new();
        let (listener, context) = moved_checkout(&mut f, false).await;
        let id = f.project["id"].as_str().unwrap();
        let mut project = crate::governance::project(&f.db, id).unwrap();
        let other = uuid::Uuid::new_v4().to_string();
        project["sources"].as_array_mut().unwrap().push(json!({
            "id":other,"name":"linked","repository":verified()["repository"],"repositoryRevision":1
        }));
        db::upsert(&f.db, "projects", id, id, &project).unwrap();
        let before = crate::governance::project(&f.db, id).unwrap();
        let mut verify = verify_request(id);
        verify["input"]["previousRemote"] = json!("former/desktop");
        let lookup =
            json!({"action":"match-source","input":{"projectId":id,"remote":"team/renamed"}});
        let server = tokio::spawn(serve(
            listener,
            vec![
                (
                    ACTION,
                    verify,
                    409,
                    json!({"error":"This repository is already linked to a source in this project"}),
                ),
                (
                    ACTION,
                    lookup,
                    200,
                    json!({"state":"matched","sourceId":other}),
                ),
            ],
        ));
        let review = repository_command(
            "verify-source-folder".into(),
            json!({"projectId":id,"sourceId":SOURCE,"path":f.root}),
            context,
        )
        .await
        .unwrap();
        assert_eq!(review["matchingSource"]["id"], other);
        assert_eq!(crate::governance::project(&f.db, id).unwrap(), before);
        finish(server).await;
    }

    #[tokio::test]
    async fn owner_confirms_the_original_clone_remote_to_repair_a_pin_only_source() {
        let mut f = Fixture::new();
        let (listener, context) = moved_checkout(&mut f, false).await;
        let id = f.project["id"].as_str().unwrap();
        let queued = f.outbox();
        let mut check = verify_request(id);
        check["input"]["previousRemote"] = json!("former/desktop");
        let mut repair = check.clone();
        repair["action"] = json!("repair-source");
        repair["input"]["expectedRemoteKey"] = json!(key_for_remote(ORIGINAL));
        repair["input"]["expectedRevision"] = json!(0);
        repair["input"]["expectedRepositoryId"] = json!("42");
        let mut offer = verified();
        offer["state"] = json!("repairable");
        offer["bindingRevision"] = json!(0);
        let mut updated = f.project.clone();
        updated["sources"][0]["repository"] = verified()["repository"].clone();
        updated["sources"][0]["repositoryRevision"] = json!(1);
        let server = tokio::spawn(serve(
            listener,
            vec![
                (ACTION, check.clone(), 200, offer.clone()),
                (ACTION, check, 200, offer),
                (ACTION, repair, 200, verified()),
                capabilities(),
                (CATALOG_ROUTE, Value::Null, 200, json!([updated])),
                (ACTION, verify_request(id), 200, verified()),
            ],
        ));
        let mut input = json!({"projectId":id,"sourceId":SOURCE,"path":f.root});
        let review = repository_command(
            "verify-source-folder".into(),
            input.clone(),
            context.clone(),
        )
        .await
        .unwrap();
        assert_eq!(review["state"], "repairable");
        assert_eq!(review["previousRemote"], "former/desktop");
        assert!(
            crate::governance::project(&f.db, id).unwrap()["sources"][0]["repository"].is_null()
        );
        input["previousRemote"] = review["previousRemote"].clone();
        input["expectedRemoteKey"] = review["expectedRemoteKey"].clone();
        input["expectedRevision"] = review["expectedRevision"].clone();
        input["expectedRepositoryId"] = review["repository"]["id"].clone();
        let result = repository_command("repair-source-folder".into(), input, context)
            .await
            .unwrap();
        assert_eq!(result["state"], "connected");
        finish(server).await;
        assert_connected(&f);
        assert_eq!(f.outbox(), queued);
    }
}
