//! Knowledge roles on this Mac: a new project asks for them when the service
//! offers them.
use super::*;
use crate::test_http::serve;

/// Creates a project against a loopback service with these capabilities, which
/// expects this `POST /v2/projects` body.
async fn create(capabilities: Value, expected: Value) {
    let f = Fixture::new();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    db::set(
        &f.db,
        "config",
        &json!({"apiUrl": format!("http://{}", listener.local_addr().unwrap())}),
    )
    .unwrap();
    crate::env::test_support::install_memory_keychain();
    let owner = db::get(&f.db, "user").unwrap();
    crate::auth::test_session(
        &json!({"user":{"id":owner},"access_token":"fixture","refresh_token":"fixture"}),
    )
    .unwrap();
    let id = uuid::Uuid::new_v4().to_string();
    let created = json!({"id":id,"name":"Roles","role":"owner"});
    let server = tokio::spawn(serve(
        listener,
        vec![
            (
                "GET /v2/projects/capabilities",
                Value::Null,
                200,
                capabilities,
            ),
            ("POST /v2/projects", expected, 200, created.clone()),
            (
                "GET /v2/projects?includeArchived=true&projectLifecycle=1",
                Value::Null,
                200,
                json!([created]),
            ),
            ("GET /v2/instance", Value::Null, 200, json!({})),
        ],
    ));
    let project =
        crate::commands::cloud_action_scoped("create".into(), json!({"name":"Roles"}), None, None)
            .await
            .unwrap();
    assert_eq!(project["id"], id);
    tokio::time::timeout(std::time::Duration::from_secs(10), server)
        .await
        .expect("The service is still waiting for a request")
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_project_asks_for_knowledge_roles_only_when_the_service_offers_them() {
    create(
        json!({"governance":1,"rolePolicies":1,"knowledgeRoles":1}),
        json!({"name":"Roles","governance":1,"rolePolicies":1,"knowledgeRoles":1}),
    )
    .await;
    // An older service keeps creating projects as before.
    create(
        json!({"governance":1,"rolePolicies":1}),
        json!({"name":"Roles","governance":1,"rolePolicies":1}),
    )
    .await;
}
