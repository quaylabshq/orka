use super::*;
use crate::{
    db,
    test_http::{read_request, respond},
    tests::Fixture,
};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};
use tokio::io::BufReader;

/// The device the fixture's account registered.
const DEVICE: &str = "0c8d7f4e-2b1a-4c3d-9e8f-7a6b5c4d3e2f";
const HEARTBEAT: &str = "POST /v2/sync/heartbeat";
const INSTANCE: &str = "GET /v2/instance";

/// A loopback service that answers each request with the next reply it was
/// given, or 500 once there is none, and records the requests.
struct Service {
    origin: String,
    seen: Arc<Mutex<Vec<(String, Value)>>>,
    replies: Arc<Mutex<VecDeque<(u16, Value)>>>,
    task: tokio::task::JoinHandle<()>,
}

impl Service {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let replies = Arc::new(Mutex::new(VecDeque::new()));
        let (log, queue) = (Arc::clone(&seen), Arc::clone(&replies));
        let task = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let mut socket = BufReader::new(socket);
                let request = read_request(&mut socket).await;
                log.lock().unwrap().push(request);
                let next = queue.lock().unwrap().pop_front();
                let (status, reply) = next.unwrap_or((500, json!({"error": "Unexpected request"})));
                respond(socket, status, &reply).await;
            }
        });
        Self {
            origin,
            seen,
            replies,
            task,
        }
    }

    fn reply(&self, status: u16, body: Value) {
        self.replies.lock().unwrap().push_back((status, body));
    }

    /// The service that takes heartbeats, as `GET /v2/instance` answers.
    fn takes_heartbeats(&self) {
        self.reply(200, json!({"version": 1, "auth": {}, "syncHeartbeat": 1}));
    }

    /// A heartbeat's answer with no news.
    fn quiet(&self) {
        self.reply(200, answer(json!({})));
    }

    /// The requests since the last call: method and path, and JSON body.
    fn take(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut *self.seen.lock().unwrap())
    }

    fn routes(&self) -> Vec<String> {
        self.take().into_iter().map(|(route, _)| route).collect()
    }

    /// The bodies of the heartbeats since the last call.
    fn heartbeats(&self) -> Vec<Value> {
        self.take()
            .into_iter()
            .filter(|(route, _)| route == HEARTBEAT)
            .map(|(_, body)| body)
            .collect()
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// A heartbeat answer: `news` overrides the empty lists and the spacing.
fn answer(news: Value) -> Value {
    let mut answer =
        json!({"changed": [], "joined": [], "requests": [], "nextHeartbeatSeconds": 60});
    for (key, value) in news.as_object().unwrap() {
        answer[key] = value.clone();
    }
    answer
}

/// Signs the fixture in to `service`, with its project in the account's cache
/// and the device the account registered.
fn sign_in(f: &mut Fixture, service: &Service) {
    let owner = db::get(&f.db, "user").unwrap();
    db::set(&f.db, "config", &json!({"apiUrl": service.origin})).unwrap();
    crate::env::test_support::install_memory_keychain();
    crate::auth::test_session(&json!({
        "user": {"id": owner},
        "access_token": "fixture",
        "refresh_token": "fixture",
        "expires_at": i64::MAX
    }))
    .unwrap();
    f.db = db::open().unwrap();
    let id = f.project["id"].as_str().unwrap();
    db::upsert(&f.db, "projects", id, id, &f.project).unwrap();
    db::set(&f.db, "device", &json!(DEVICE)).unwrap();
}

fn project(f: &Fixture) -> String {
    f.project["id"].as_str().unwrap().to_owned()
}

/// Adds a project with `fields` to the account's cache and returns its ID.
fn add_project(f: &Fixture, fields: Value) -> String {
    let id = uuid::Uuid::new_v4().to_string();
    let mut value = json!({"id": id, "name": "Another"});
    for (key, field) in fields.as_object().unwrap() {
        value[key] = field.clone();
    }
    db::upsert(&f.db, "projects", &id, &id, &value).unwrap();
    id
}

async fn signed_in() -> (Fixture, Service, Heartbeat) {
    let mut f = Fixture::new();
    let service = Service::start().await;
    sign_in(&mut f, &service);
    (f, service, Heartbeat::new())
}

/// Makes the next heartbeat due now.
fn due(heartbeat: &mut Heartbeat) {
    heartbeat.due = Instant::now();
}

#[tokio::test]
async fn a_service_without_heartbeats_gets_presence_only_until_it_takes_them() {
    let (_f, service, mut heartbeat) = signed_in().await;
    service.reply(200, json!({"version": 1, "auth": {}}));
    heartbeat.beat().await;
    assert_eq!(service.routes(), [INSTANCE]);

    // The answer holds for a while, so later beats ask nothing.
    due(&mut heartbeat);
    heartbeat.beat().await;
    assert_eq!(service.routes(), Vec::<String>::new());

    // Then the service is asked again, and an updated one gets heartbeats.
    let (origin, takes, until) = heartbeat.service.take().unwrap();
    assert!(!takes);
    assert!(until >= Instant::now() + RECHECK - Duration::from_secs(60));
    heartbeat.service = Some((origin, false, Instant::now()));
    due(&mut heartbeat);
    service.takes_heartbeats();
    service.quiet();
    heartbeat.beat().await;
    assert_eq!(service.routes(), [INSTANCE, HEARTBEAT]);

    // A service that takes heartbeats isn't asked again.
    due(&mut heartbeat);
    service.quiet();
    heartbeat.beat().await;
    assert_eq!(service.routes(), [HEARTBEAT]);
}

#[tokio::test]
async fn a_heartbeat_lists_each_synced_project_with_its_cursor_and_policy_revision() {
    let (f, service, mut heartbeat) = signed_in().await;
    let first = project(&f);
    let fresh = add_project(&f, json!({}));
    for hidden in [
        json!({"hidden": true}),
        json!({"revoked": true}),
        json!({"archivedAt": "2026-12-01T00:00:00Z"}),
        json!({"deletedAt": "2026-12-01T00:00:00Z", "purgeAfter": "2026-12-31T00:00:00Z"}),
    ] {
        add_project(&f, hidden);
    }
    db::upsert(&f.db, "projects", "local", "local", &json!({"id": "local"})).unwrap();
    f.db.execute("INSERT INTO cursors VALUES(?,12)", [&first])
        .unwrap();
    db::set(&f.db, &format!("policyRevision:{first}"), &json!(3)).unwrap();
    db::set(&f.db, &format!("policyRevision:{fresh}"), &Value::Null).unwrap();

    service.takes_heartbeats();
    service.quiet();
    heartbeat.beat().await;
    let mut listed = vec![
        json!({"projectId": first, "cursor": 12, "policyRevision": 3}),
        json!({"projectId": fresh, "cursor": 0}),
    ];
    listed.sort_by_key(|project| project["projectId"].as_str().unwrap().to_owned());
    assert_eq!(
        service.heartbeats(),
        [json!({
            "deviceId": DEVICE,
            "appVersion": env!("CARGO_PKG_VERSION"),
            "projects": listed,
        })]
    );
}

#[tokio::test]
async fn the_next_heartbeat_waits_as_long_as_the_service_asks() {
    let (_f, service, mut heartbeat) = signed_in().await;
    service.takes_heartbeats();
    service.reply(200, answer(json!({"nextHeartbeatSeconds": 120})));
    let sent = Instant::now();
    heartbeat.beat().await;
    assert!(heartbeat.due >= sent + Duration::from_secs(120));
    assert!(heartbeat.due <= Instant::now() + Duration::from_secs(120));
    heartbeat.beat().await;
    assert_eq!(service.routes(), [INSTANCE, HEARTBEAT]);

    // A failed heartbeat waits a minute.
    due(&mut heartbeat);
    service.reply(503, json!({"error": "Service unavailable"}));
    let sent = Instant::now();
    heartbeat.beat().await;
    assert!(heartbeat.due >= sent + SPACING);
    assert!(heartbeat.due <= Instant::now() + SPACING);
}

#[tokio::test]
async fn a_service_rolled_back_to_one_without_heartbeats_is_asked_again() {
    let (_f, service, mut heartbeat) = signed_in().await;
    service.takes_heartbeats();
    service.reply(404, json!({"error": "Not found"}));
    heartbeat.beat().await;
    due(&mut heartbeat);
    service.reply(200, json!({"version": 1, "auth": {}}));
    heartbeat.beat().await;
    assert_eq!(service.routes(), [INSTANCE, HEARTBEAT, INSTANCE]);
}

#[tokio::test]
async fn a_mac_without_a_registered_device_sends_no_heartbeat() {
    let (f, service, mut heartbeat) = signed_in().await;
    f.db.execute("DELETE FROM meta WHERE key='device'", [])
        .unwrap();
    heartbeat.beat().await;
    assert_eq!(service.routes(), Vec::<String>::new());
}
