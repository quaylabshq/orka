use crate::{
    db::{self, Result},
    host, sync,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};

fn valid_avatar_url(raw: &str) -> bool {
    reqwest::Url::parse(raw).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str() == Some("avatars.githubusercontent.com")
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none()
    })
}
fn valid_avatar_data(raw: &str) -> bool {
    let Some(encoded) = raw.strip_prefix("data:image/png;base64,") else {
        return false;
    };
    if encoded.len() > 700_000 {
        return false;
    }
    let Ok(bytes) = STANDARD.decode(encoded) else {
        return false;
    };
    if bytes.len() < 33
        || bytes.len() > 524_288
        || STANDARD.encode(&bytes) != encoded
        || bytes[..8] != [137, 80, 78, 71, 13, 10, 26, 10]
        || bytes[8..12] != 13u32.to_be_bytes()
        || &bytes[12..16] != b"IHDR"
    {
        return false;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    if width == 0 || height == 0 || width > 512 || height > 512 {
        return false;
    }
    #[cfg(target_os = "macos")]
    return objc2::rc::autoreleasepool(|_| {
        use objc2_app_kit::NSBitmapImageRep;
        use objc2_foundation::NSData;
        NSBitmapImageRep::imageRepWithData(&NSData::with_bytes(&bytes)).is_some_and(|image| {
            image.pixelsWide() == width as isize
                && image.pixelsHigh() == height as isize
                && !image.bitmapData().is_null()
        })
    });
    #[cfg(not(target_os = "macos"))]
    {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(&bytes));
        decoder.set_limits(png::Limits {
            bytes: 8 * 1024 * 1024,
        });
        let Ok(mut reader) = decoder.read_info() else {
            return false;
        };
        let Some(size) = reader.output_buffer_size() else {
            return false;
        };
        reader.next_frame(&mut vec![0; size]).is_ok() && reader.finish().is_ok()
    }
}
fn validate(input: &Value) -> Result<Value> {
    let name = input["displayName"].as_str().unwrap_or("").trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err("Enter a name of up to 80 characters".into());
    }
    let role = input["jobRole"].as_str().unwrap_or("").trim();
    if role.chars().count() > 80 {
        return Err("Choose a role of up to 80 characters".into());
    }
    if input["avatarUrl"]
        .as_str()
        .is_some_and(|v| !valid_avatar_url(v))
    {
        return Err("Choose your GitHub photo or upload a photo".into());
    }
    if input["avatarData"]
        .as_str()
        .is_some_and(|v| !valid_avatar_data(v))
    {
        return Err("Choose a PNG photo up to 512 by 512 pixels".into());
    }
    let mut data = json!({"displayName":name,"jobRole":if role.is_empty(){Value::Null}else{json!(role)},"avatarUrl":input["avatarUrl"],"avatarData":input["avatarData"],"source":"user"});
    if let Some(list) = input["agents"].as_array() {
        let mut agents: Vec<&str> = Vec::new();
        for agent in list {
            let agent = agent
                .as_str()
                .filter(|agent| AGENTS.contains(agent))
                .ok_or("Choose agents from the list")?;
            if !agents.contains(&agent) {
                agents.push(agent);
            }
        }
        data["agents"] = json!(agents);
    }
    if !input["company"].is_null() {
        let company = input["company"].as_str().unwrap_or("").trim();
        if company.chars().count() > 80 {
            return Err("Enter a company name of up to 80 characters".into());
        }
        data["company"] = if company.is_empty() {
            Value::Null
        } else {
            json!(company)
        };
    }
    Ok(data)
}
/// The agents a person can list on their profile, as the service names them.
const AGENTS: [&str; 10] = [
    "claude-code",
    "codex",
    "cursor",
    "github-copilot",
    "gemini-cli",
    "windsurf",
    "cline",
    "opencode",
    "zed",
    "other",
];
const ACCOUNT_CHANGED: &str = "Account or service changed. Reopen profile setup.";

fn lists_agents(caps: &Value) -> bool {
    caps["profile"]["agents"] == true && caps["profile"]["company"] == true
}
fn supports_profile_v2(caps: &Value) -> bool {
    caps["onboarding"] == 1 && caps["profile"]["version"] == 2
}
fn supports_details(caps: &Value) -> bool {
    supports_profile_v2(caps) && caps["profile"]["conditionalSave"] == 1
}
/// The part of a profile a service that predates agents and company can store.
fn without_agents(data: &Value) -> Value {
    let mut data = data.clone();
    if let Some(fields) = data.as_object_mut() {
        fields.remove("agents");
        fields.remove("company");
    }
    data
}
async fn capabilities(origin: &str) -> Result<Value> {
    host::get().capabilities(origin.into()).await
}
fn read_state(
    expected_scope: Option<(&str, &str)>,
) -> Result<(db::CacheScope, Value, Value, Value)> {
    let scope = db::CacheScope::current()?;
    let db = scope.open()?;
    let owner = db::get(&db, "user")?;
    let service = db::get(&db, "config")?["apiUrl"].clone();
    if let Some((expected_owner, expected_service)) = expected_scope {
        if owner.as_str() != Some(expected_owner) || service.as_str() != Some(expected_service) {
            return Err(ACCOUNT_CHANGED.into());
        }
    }
    if !owner.is_string() {
        return Err("Sign in first".into());
    }
    let profile = db::get(&db, "accountProfile")?;
    Ok((scope, owner, service, profile))
}
fn update_profile(
    scope: &db::CacheScope,
    owner: &Value,
    service: &Value,
    update: impl FnOnce(&mut Value),
) -> Result<()> {
    let current_scope = db::CacheScope::current()?;
    if current_scope != *scope {
        return Err(ACCOUNT_CHANGED.into());
    }
    let mut db = current_scope.open()?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    if db::CacheScope::current()? != *scope
        || db::get(&tx, "user")? != *owner
        || db::get(&tx, "config")?["apiUrl"] != *service
    {
        return Err(ACCOUNT_CHANGED.into());
    }
    let mut stored = db::get(&tx, "accountProfile")?;
    update(&mut stored);
    db::set(&tx, "accountProfile", &stored)?;
    tx.commit().map_err(|e| e.to_string())
}
fn write_profile(
    scope: &db::CacheScope,
    owner: &Value,
    service: &Value,
    profile: &Value,
) -> Result<()> {
    update_profile(scope, owner, service, |stored| *stored = profile.clone())
}
#[cfg(test)]
type GithubPreviewOverride = std::sync::Arc<dyn Fn(&str) -> Result<String> + Send + Sync>;
#[cfg(test)]
static GITHUB_PREVIEW_OVERRIDE: std::sync::Mutex<Option<GithubPreviewOverride>> =
    std::sync::Mutex::new(None);
async fn github_preview(url: &str) -> Result<String> {
    if !valid_avatar_url(url) {
        return Err("Invalid photo address".into());
    }
    #[cfg(test)]
    if let Some(override_fn) = GITHUB_PREVIEW_OVERRIDE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
    {
        return override_fn(url);
    }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|_| "Could not load your GitHub photo")?;
    if !response.status().is_success() {
        return Err("Could not load your GitHub photo".into());
    }
    let mime = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .to_string();
    if !["image/png", "image/jpeg", "image/webp"].contains(&mime.as_str())
        || response.content_length().is_some_and(|n| n > 1_048_576)
    {
        return Err("Unsupported photo".into());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Could not load your photo")?
    {
        if bytes.len() + chunk.len() > 1_048_576 {
            return Err("Photo is too large".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(format!("data:{mime};base64,{}", STANDARD.encode(bytes)))
}
async fn refresh_avatar_preview(profile: &mut Value) {
    let Some(url) = profile["avatarUrl"].as_str().map(str::to_owned) else {
        profile["avatarPreview"] = Value::Null;
        return;
    };
    if profile["avatarPreview"].is_null() {
        if let Ok(data) = github_preview(&url).await {
            profile["avatarPreview"] = json!(data);
        }
    }
}
async fn fetch_or_seed_profile(
    owner: &str,
    origin: &str,
    profile: &Value,
) -> Result<Option<Value>> {
    match sync::api_at(owner, origin, "GET", "/v2/profile", None).await {
        Ok(saved) => Ok(Some(saved)),
        Err(error) if sync::SyncError(&error).status() == Some(404) => {
            let name = profile["displayName"].as_str().unwrap_or("").trim();
            if name.is_empty() {
                return Ok(None);
            }
            let name: String = name.chars().take(80).collect();
            let avatar_url = profile["avatarUrl"]
                .as_str()
                .filter(|url| valid_avatar_url(url));
            let source = match profile["source"].as_str() {
                Some("github" | "email" | "user") => profile["source"].as_str().unwrap(),
                _ if avatar_url.is_some() => "github",
                _ => "email",
            };
            let input = json!({
                "displayName": name,
                "avatarUrl": avatar_url,
                "source": source,
                "ifAbsent": true,
            });
            let saved = sync::api_at(owner, origin, "PUT", "/v2/profile", Some(&input)).await?;
            if saved["displayName"].is_string() {
                Ok(Some(saved))
            } else {
                Ok(Some(
                    sync::api_at(owner, origin, "GET", "/v2/profile", None).await?,
                ))
            }
        }
        Err(error) => Err(error),
    }
}
#[cfg(test)]
pub async fn load() -> Result<Value> {
    load_scoped(None).await
}
pub(crate) async fn load_scoped(expected_scope: Option<(&str, &str)>) -> Result<Value> {
    let (scope, owner, service, mut profile) = read_state(expected_scope)?;
    if !profile["displayName"].is_string() {
        let user = host::get().signed_in_user()?;
        let metadata = &user["user_metadata"];
        let email = user["email"].as_str().unwrap_or("");
        let name = metadata["full_name"]
            .as_str()
            .or(metadata["name"].as_str())
            .or(metadata["user_name"].as_str())
            .unwrap_or_else(|| email.split('@').next().unwrap_or(""));
        let github = metadata["avatar_url"]
            .as_str()
            .filter(|url| valid_avatar_url(url));
        profile = json!({"displayName":name.chars().take(80).collect::<String>(),"jobRole":null,"avatarUrl":github,"avatarData":null,"email":email,"supported":false,"pending":false,"source":if github.is_some(){"github"}else{"email"}});
        write_profile(&scope, &owner, &service, &profile)?;
    }
    let owner_str = owner.as_str().ok_or("Sign in first")?;
    let previous_avatar_url = profile["avatarUrl"].clone();
    match service.as_str() {
        Some(origin) => match capabilities(origin).await {
            Ok(caps) => {
                profile["supported"] = json!(caps["onboarding"] == 1);
                profile["detailsSupported"] = json!(supports_details(&caps));
                profile["agentsSupported"] = json!(lists_agents(&caps));
                profile["offline"] = json!(false);
                if profile["supported"] == true && profile["pending"] != true {
                    if let Some(saved) = fetch_or_seed_profile(owner_str, origin, &profile).await? {
                        for key in [
                            "displayName",
                            "jobRole",
                            "avatarUrl",
                            "avatarData",
                            "source",
                            "revision",
                        ] {
                            profile[key] = saved[key].clone();
                        }
                        if lists_agents(&caps) && profile["agentsPending"] != true {
                            profile["agents"] = saved["agents"].clone();
                            profile["company"] = saved["company"].clone();
                        }
                    }
                }
            }
            Err(_) => profile["offline"] = json!(true),
        },
        None => profile["offline"] = json!(true),
    }
    if profile["avatarUrl"] != previous_avatar_url {
        profile["avatarPreview"] = Value::Null;
    }
    refresh_avatar_preview(&mut profile).await;
    write_profile(&scope, &owner, &service, &profile)?;
    Ok(profile)
}
pub(crate) async fn save_scoped(
    input: Value,
    expected_scope: Option<(&str, &str)>,
) -> Result<Value> {
    save_with_confirmation(input, false, expected_scope).await
}
#[cfg(test)]
pub async fn save_confirmed(input: Value) -> Result<Value> {
    save_confirmed_scoped(input, None).await
}
pub(crate) async fn save_confirmed_scoped(
    input: Value,
    expected_scope: Option<(&str, &str)>,
) -> Result<Value> {
    save_with_confirmation(input, true, expected_scope).await
}
async fn save_with_confirmation(
    input: Value,
    require_confirmation: bool,
    expected_scope: Option<(&str, &str)>,
) -> Result<Value> {
    let mut data = validate(&input)?;
    let (scope, owner, service, old) = read_state(expected_scope)?;
    let owner_str = owner.as_str().ok_or("Sign in first")?;
    let origin = service.as_str().ok_or("Sign in first")?;
    let mut profile = data.clone();
    profile["email"] = old["email"].clone();
    profile["avatarPreview"] =
        if profile["avatarUrl"].is_string() && profile["avatarUrl"] == old["avatarUrl"] {
            old["avatarPreview"].clone()
        } else {
            Value::Null
        };
    let caps = capabilities(origin).await?;
    let supported = supports_profile_v2(&caps);
    let details_supported = supports_details(&caps);
    if require_confirmation && !details_supported {
        return Err(
            "This service does not support profile edits yet. Your changes have not been saved."
                .into(),
        );
    }
    if require_confirmation {
        let revision = input["expectedRevision"]
            .as_str()
            .filter(|v| !v.is_empty() && v.len() <= 64)
            .ok_or("Reload your profile before saving.")?;
        data["expectedRevision"] = json!(revision);
    }
    let agents = lists_agents(&caps);
    for key in ["agents", "company"] {
        if data.get(key).is_none() {
            profile[key] = old[key].clone();
        }
    }
    if supported {
        let sent = if agents {
            data.clone()
        } else {
            without_agents(&data)
        };
        let saved = sync::api_at(owner_str, origin, "PUT", "/v2/profile", Some(&sent)).await?;
        profile["revision"] = saved["revision"].clone();
    }
    refresh_avatar_preview(&mut profile).await;
    profile["supported"] = json!(caps["onboarding"] == 1);
    profile["detailsSupported"] = json!(details_supported);
    profile["agentsSupported"] = json!(agents);
    profile["pending"] = json!(!supported);
    // Agents and company wait on this Mac until the service can store them.
    profile["agentsPending"] = json!(if data.get("agents").is_some()
        || data.get("company").is_some()
    {
        !(supported && agents)
    } else {
        old["agentsPending"] == true && !(supported && agents)
    });
    write_profile(&scope, &owner, &service, &profile)?;
    Ok(profile)
}
pub async fn flush_pending() -> Result<()> {
    let (scope, owner, service, profile) = {
        let scope = db::CacheScope::current()?;
        let db = scope.open()?;
        let profile = db::get(&db, "accountProfile")?;
        if profile["pending"] != true && profile["agentsPending"] != true {
            return Ok(());
        }
        let owner = db::get(&db, "user")?;
        let service = db::get(&db, "config")?["apiUrl"].clone();
        (scope, owner, service, profile)
    };
    let owner_str = owner.as_str().ok_or("Sign in first")?;
    let origin = service.as_str().ok_or("Sign in first")?;
    let caps = capabilities(origin).await?;
    if !supports_profile_v2(&caps) {
        return Ok(());
    }
    if profile["pending"] == true {
        save_with_confirmation(profile, false, Some((owner_str, origin))).await?;
    } else if lists_agents(&caps) {
        // The rest of the profile may have changed on another Mac since, so only the waiting fields are sent.
        let current = sync::api_at(owner_str, origin, "GET", "/v2/profile", None).await?;
        let input = json!({"displayName":current["displayName"],"avatarUrl":current["avatarUrl"],"source":current["source"],"agents":profile["agents"],"company":profile["company"],"expectedRevision":current["revision"]});
        let saved = sync::api_at(owner_str, origin, "PUT", "/v2/profile", Some(&input)).await?;
        update_profile(&scope, &owner, &service, |stored| {
            stored["revision"] = saved["revision"].clone();
            stored["agentsSupported"] = json!(true);
            stored["agentsPending"] = json!(false);
        })?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_input_is_bounded_and_roles_are_not_permissions() {
        let photo = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGMQMgn7DwAClAGcHVtGXwAAAABJRU5ErkJggg==";
        assert!(valid_avatar_data(photo));
        #[cfg(not(target_os = "macos"))]
        assert!(!valid_avatar_data("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a3ioAAAAASUVORK5CYII="));
        assert!(!valid_avatar_data("data:image/svg+xml;base64,PHN2Zy8+"));
        assert!(!valid_avatar_url(
            "https://avatars.githubusercontent.com.evil.test/a"
        ));
        assert!(!valid_avatar_url(
            "https://user@avatars.githubusercontent.com/a"
        ));
        let data = validate(&json!({"displayName":" Alex ","jobRole":" Designer ","role":"owner","avatarData":photo})).unwrap();
        assert_eq!(data["displayName"], "Alex");
        assert_eq!(data["jobRole"], "Designer");
        assert!(data.get("role").is_none());
        assert!(validate(&json!({"displayName":" "})).is_err());
        let listed = validate(&json!({"displayName":"Alex","agents":["codex","claude-code","codex"],"company":" Acme Inc. "})).unwrap();
        assert_eq!(listed["agents"], json!(["codex", "claude-code"]));
        assert_eq!(listed["company"], "Acme Inc.");
        assert!(data.get("agents").is_none() && data.get("company").is_none());
        assert_eq!(
            validate(&json!({"displayName":"Alex","company":" "})).unwrap()["company"],
            Value::Null
        );
        assert!(validate(&json!({"displayName":"Alex","agents":["not-an-agent"]})).is_err());
        assert!(validate(&json!({"displayName":"Alex","company":"a".repeat(81)})).is_err());
        let older = without_agents(&listed);
        assert!(older.get("agents").is_none() && older.get("company").is_none());
        assert_eq!(older["displayName"], "Alex");
        assert!(lists_agents(
            &json!({"profile":{"agents":true,"company":true}})
        ));
        assert!(!lists_agents(&json!({"profile":{"version":2}})));
        assert!(supports_details(
            &json!({"onboarding":1,"profile":{"version":2,"conditionalSave":1}})
        ));
        assert!(!supports_details(
            &json!({"onboarding":0,"profile":{"version":2,"conditionalSave":1}})
        ));
        assert!(!supports_details(
            &json!({"onboarding":1,"profile":{"version":2,"conditionalSave":0}})
        ));
    }

    #[cfg(all(feature = "desktop", unix))]
    mod integration {
        use super::*;
        use crate::test_http::{read_request, respond, serve};
        use crate::tests::Fixture;
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};
        use tokio::io::BufReader;
        use tokio::net::TcpListener;
        use uuid::Uuid;

        struct PreviewGuard;
        impl PreviewGuard {
            fn install(f: impl Fn(&str) -> Result<String> + Send + Sync + 'static) -> Self {
                *GITHUB_PREVIEW_OVERRIDE
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(f));
                Self
            }
        }
        impl Drop for PreviewGuard {
            fn drop(&mut self) {
                *GITHUB_PREVIEW_OVERRIDE
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = None;
            }
        }

        fn full_capabilities() -> Value {
            json!({
                "version": 1,
                "onboarding": 1,
                "profile": {
                    "version": 2,
                    "jobRole": true,
                    "avatarUpload": true,
                    "conditionalSave": 1,
                    "agents": true,
                    "company": true
                },
                "auth": {"password": true, "github": true, "magicLink": true}
            })
        }

        fn sign_in_as(f: &mut Fixture, user_id: &str, url: &str, user_metadata: Value) {
            db::set(&f.db, "config", &json!({"apiUrl": url})).unwrap();
            crate::test_support::install_memory_keychain();
            crate::auth::test_session(&json!({
                "user": {
                    "id": user_id,
                    "email": "",
                    "user_metadata": user_metadata
                },
                "access_token": format!("token-{user_id}"),
                "refresh_token": "unused",
                "expires_at": chrono::Utc::now().timestamp() + 86400
            }))
            .unwrap();
            f.db = db::open().unwrap();
            db::set(&f.db, "user", &json!(user_id)).unwrap();
        }

        async fn bind_server() -> (TcpListener, String) {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            (listener, url)
        }

        async fn finish_thread<T>(handle: std::thread::JoinHandle<T>) -> T {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !handle.is_finished() {
                assert!(Instant::now() < deadline, "Worker thread timed out");
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            handle.join().unwrap()
        }

        #[test]
        fn profile_load_and_save_succeed_while_workspace_lock_is_held() {
            let mut f = Fixture::new();
            let runtime = tokio::runtime::Runtime::new().unwrap();
            runtime.block_on(async {
                let (listener, url) = bind_server().await;
                let owner = Uuid::new_v4().to_string();
                sign_in_as(&mut f, &owner, &url, json!({"full_name": "Alex"}));
                let context = json!({"user": owner, "service": url});

                let server_profile = json!({
                    "displayName": "Alex",
                    "jobRole": "Engineer",
                    "avatarUrl": null,
                    "avatarData": null,
                    "agents": ["codex"],
                    "company": "Acme",
                    "source": "user",
                    "revision": "rev-1"
                });
                let saved_onboarding = json!({"revision": "rev-2"});
                let saved_settings = json!({"revision": "rev-3"});

                let server = tokio::spawn(serve(
                    listener,
                    vec![
                        ("GET /v2/instance", Value::Null, 200, full_capabilities()),
                        ("GET /v2/profile", Value::Null, 200, server_profile.clone()),
                        ("GET /v2/instance", Value::Null, 200, full_capabilities()),
                        (
                            "PUT /v2/profile",
                            json!({
                                "displayName": "Alex Onboarding",
                                "jobRole": "Builder",
                                "avatarUrl": null,
                                "avatarData": null,
                                "source": "user"
                            }),
                            200,
                            saved_onboarding,
                        ),
                        ("GET /v2/instance", Value::Null, 200, full_capabilities()),
                        (
                            "PUT /v2/profile",
                            json!({
                                "displayName": "Alex Settings",
                                "jobRole": "Staff Engineer",
                                "avatarUrl": null,
                                "avatarData": null,
                                "source": "user",
                                "expectedRevision": "rev-2"
                            }),
                            200,
                            saved_settings,
                        ),
                        ("GET /v2/instance", Value::Null, 200, full_capabilities()),
                        ("GET /v2/profile", Value::Null, 200, server_profile),
                        ("GET /v2/instance", Value::Null, 200, full_capabilities()),
                        (
                            "PUT /v2/profile",
                            json!({
                                "displayName": "Alex Direct",
                                "jobRole": null,
                                "avatarUrl": null,
                                "avatarData": null,
                                "source": "user",
                                "expectedRevision": "rev-1"
                            }),
                            200,
                            json!({"revision": "rev-4"}),
                        ),
                    ],
                ));

                // Hold workspace.lock exclusively as an active account-wide sync does.
                let _sync_lock = crate::projects::lock().unwrap();
                assert!(crate::projects::lock().is_err());

                let loaded = crate::onboarding::onboarding_command(
                    "profile".into(),
                    json!({}),
                    Some(context.clone()),
                )
                .await
                .unwrap();
                assert_eq!(loaded["displayName"], "Alex");
                assert_eq!(loaded["revision"], "rev-1");

                let onboarding_saved = crate::onboarding::onboarding_command(
                    "save-profile".into(),
                    json!({"displayName": "Alex Onboarding", "jobRole": "Builder"}),
                    Some(context.clone()),
                )
                .await
                .unwrap();
                assert_eq!(onboarding_saved["revision"], "rev-2");

                let settings_saved = crate::onboarding::onboarding_command(
                    "save-settings-profile".into(),
                    json!({
                        "displayName": "Alex Settings",
                        "jobRole": "Staff Engineer",
                        "expectedRevision": "rev-2"
                    }),
                    Some(context),
                )
                .await
                .unwrap();
                assert_eq!(settings_saved["revision"], "rev-3");

                // Direct account_profile::load() and save_confirmed() also succeed.
                let direct_loaded = load().await.unwrap();
                assert_eq!(direct_loaded["revision"], "rev-1");
                let direct_saved = save_confirmed(json!({
                    "displayName": "Alex Direct",
                    "expectedRevision": "rev-1"
                }))
                .await
                .unwrap();
                assert_eq!(direct_saved["revision"], "rev-4");

                server.await.unwrap();
            });
        }

        #[test]
        fn profile_load_reads_before_writing_and_only_seeds_non_empty_on_404() {
            let mut f = Fixture::new();
            let runtime = tokio::runtime::Runtime::new().unwrap();
            runtime.block_on(async {
                let (listener, url) = bind_server().await;
                let owner = Uuid::new_v4().to_string();
                // Empty metadata + empty email produces empty initial local displayName.
                sign_in_as(&mut f, &owner, &url, json!({}));

                let existing_remote = json!({
                    "displayName": "Remote Existing",
                    "jobRole": "Designer",
                    "avatarUrl": null,
                    "avatarData": null,
                    "agents": ["claude-code"],
                    "company": "Orka",
                    "source": "user",
                    "revision": "rev-existing"
                });
                let seeded_remote = json!({
                    "displayName": "Local Seed",
                    "jobRole": null,
                    "avatarUrl": null,
                    "avatarData": null,
                    "agents": null,
                    "company": null,
                    "source": "email",
                    "revision": "rev-seeded"
                });

                let server = tokio::spawn(serve(
                    listener,
                    vec![
                        // 1. Existing profile on server + empty local displayName:
                        //    GET only, NO PUT.
                        ("GET /v2/instance", Value::Null, 200, full_capabilities()),
                        ("GET /v2/profile", Value::Null, 200, existing_remote),
                        // 2. Missing profile on server (404) + empty local displayName:
                        //    GET only, NO PUT (would 400 on empty name).
                        ("GET /v2/instance", Value::Null, 200, full_capabilities()),
                        (
                            "GET /v2/profile",
                            Value::Null,
                            404,
                            json!({"error": "Profile not set up yet"}),
                        ),
                        // 3. Missing profile on server (404) + non-empty local displayName:
                        //    GET then PUT with ifAbsent: true.
                        ("GET /v2/instance", Value::Null, 200, full_capabilities()),
                        (
                            "GET /v2/profile",
                            Value::Null,
                            404,
                            json!({"error": "Profile not set up yet"}),
                        ),
                        (
                            "PUT /v2/profile",
                            json!({
                                "displayName": "Local Seed",
                                "avatarUrl": null,
                                "source": "email",
                                "ifAbsent": true
                            }),
                            200,
                            seeded_remote,
                        ),
                    ],
                ));

                // Case 1: Empty local displayName loads existing remote profile without PUT.
                let loaded = load().await.unwrap();
                assert_eq!(loaded["displayName"], "Remote Existing");
                assert_eq!(loaded["revision"], "rev-existing");

                // Case 2: Clear local displayName and get 404 -> no PUT, succeeds cleanly.
                db::set(
                    &f.db,
                    "accountProfile",
                    &json!({"displayName": "", "avatarUrl": null, "source": "email", "pending": false}),
                )
                .unwrap();
                let empty_missing = load().await.unwrap();
                assert_eq!(empty_missing["displayName"], "");
                assert_eq!(empty_missing["supported"], true);
                assert_eq!(empty_missing["detailsSupported"], true);

                // Case 3: Non-empty local displayName and 404 -> seeds with PUT ifAbsent: true.
                db::set(
                    &f.db,
                    "accountProfile",
                    &json!({"displayName": "Local Seed", "avatarUrl": null, "source": "email", "pending": false}),
                )
                .unwrap();
                let seeded = load().await.unwrap();
                assert_eq!(seeded["displayName"], "Local Seed");
                assert_eq!(seeded["revision"], "rev-seeded");

                server.await.unwrap();
            });
        }

        #[test]
        fn profile_avatar_preview_invalidates_and_refreshes_on_change_or_clear() {
            let mut f = Fixture::new();
            let runtime = tokio::runtime::Runtime::new().unwrap();
            runtime.block_on(async {
                let (listener, url) = bind_server().await;
                let owner = Uuid::new_v4().to_string();
                sign_in_as(&mut f, &owner, &url, json!({"full_name": "Alex"}));

                let requested = Arc::new(Mutex::new(Vec::<String>::new()));
                let fail_url = "https://avatars.githubusercontent.com/u/3";
                let requested_clone = Arc::clone(&requested);
                let _preview_guard = PreviewGuard::install(move |avatar_url| {
                    requested_clone.lock().unwrap().push(avatar_url.to_owned());
                    if avatar_url == fail_url {
                        Err("Could not load your GitHub photo".into())
                    } else {
                        Ok(format!("data:image/png;base64,preview-for-{avatar_url}"))
                    }
                });

                let url_1 = "https://avatars.githubusercontent.com/u/1";
                let url_2 = "https://avatars.githubusercontent.com/u/2";
                let url_4 = "https://avatars.githubusercontent.com/u/4";
                db::set(
                    &f.db,
                    "accountProfile",
                    &json!({
                        "displayName": "Alex",
                        "avatarUrl": url_1,
                        "avatarPreview": "data:image/png;base64,OLD_PHOTO",
                        "source": "github",
                        "pending": false
                    }),
                )
                .unwrap();

                let server = tokio::spawn(serve(
                    listener,
                    vec![
                        // 1. Remote avatarUrl changed u/1 -> u/2 (preview fetch succeeds).
                        ("GET /v2/instance", Value::Null, 200, full_capabilities()),
                        (
                            "GET /v2/profile",
                            Value::Null,
                            200,
                            json!({
                                "displayName": "Alex",
                                "jobRole": null,
                                "avatarUrl": url_2,
                                "avatarData": null,
                                "source": "github",
                                "revision": "rev-1"
                            }),
                        ),
                        // 2. Remote avatarUrl changed u/2 -> u/3 (preview fetch fails -> cleared to null).
                        ("GET /v2/instance", Value::Null, 200, full_capabilities()),
                        (
                            "GET /v2/profile",
                            Value::Null,
                            200,
                            json!({
                                "displayName": "Alex",
                                "jobRole": null,
                                "avatarUrl": fail_url,
                                "avatarData": null,
                                "source": "github",
                                "revision": "rev-2"
                            }),
                        ),
                        // 3. Remote avatarUrl cleared to null -> stale preview cleared, no fetch.
                        ("GET /v2/instance", Value::Null, 200, full_capabilities()),
                        (
                            "GET /v2/profile",
                            Value::Null,
                            200,
                            json!({
                                "displayName": "Alex",
                                "jobRole": null,
                                "avatarUrl": null,
                                "avatarData": null,
                                "source": "user",
                                "revision": "rev-3"
                            }),
                        ),
                        // 4. save_confirmed switches avatarUrl to u/4 -> fetches fresh preview.
                        ("GET /v2/instance", Value::Null, 200, full_capabilities()),
                        (
                            "PUT /v2/profile",
                            json!({
                                "displayName": "Alex",
                                "jobRole": null,
                                "avatarUrl": url_4,
                                "avatarData": null,
                                "source": "user",
                                "expectedRevision": "rev-3"
                            }),
                            200,
                            json!({"revision": "rev-4"}),
                        ),
                        // 5. save_confirmed clears avatarUrl to null -> preview cleared, no fetch.
                        ("GET /v2/instance", Value::Null, 200, full_capabilities()),
                        (
                            "PUT /v2/profile",
                            json!({
                                "displayName": "Alex",
                                "jobRole": null,
                                "avatarUrl": null,
                                "avatarData": null,
                                "source": "user",
                                "expectedRevision": "rev-4"
                            }),
                            200,
                            json!({"revision": "rev-5"}),
                        ),
                    ],
                ));

                // 1. Changed remote URL refreshes preview.
                let changed = load().await.unwrap();
                assert_eq!(changed["avatarUrl"], url_2);
                assert_eq!(
                    changed["avatarPreview"],
                    format!("data:image/png;base64,preview-for-{url_2}")
                );

                // 2. Changed remote URL whose fetch fails clears stale preview to null.
                let failed_refresh = load().await.unwrap();
                assert_eq!(failed_refresh["avatarUrl"], fail_url);
                assert_eq!(failed_refresh["avatarPreview"], Value::Null);

                // Seed a stale preview again to prove clearing avatarUrl -> null wipes it.
                db::set(
                    &f.db,
                    "accountProfile",
                    &json!({
                        "displayName": "Alex",
                        "avatarUrl": url_2,
                        "avatarPreview": "data:image/png;base64,STALE_BEFORE_CLEAR",
                        "source": "github",
                        "pending": false
                    }),
                )
                .unwrap();

                // 3. Remote avatarUrl cleared -> avatarPreview cleared to null.
                let cleared = load().await.unwrap();
                assert_eq!(cleared["avatarUrl"], Value::Null);
                assert_eq!(cleared["avatarPreview"], Value::Null);

                // 4. save_confirmed with new avatarUrl refreshes avatarPreview.
                let saved_new = save_confirmed(json!({
                    "displayName": "Alex",
                    "avatarUrl": url_4,
                    "expectedRevision": "rev-3"
                }))
                .await
                .unwrap();
                assert_eq!(saved_new["avatarUrl"], url_4);
                assert_eq!(
                    saved_new["avatarPreview"],
                    format!("data:image/png;base64,preview-for-{url_4}")
                );

                // 5. save_confirmed clearing avatarUrl clears avatarPreview.
                let saved_cleared = save_confirmed(json!({
                    "displayName": "Alex",
                    "avatarUrl": null,
                    "expectedRevision": "rev-4"
                }))
                .await
                .unwrap();
                assert_eq!(saved_cleared["avatarUrl"], Value::Null);
                assert_eq!(saved_cleared["avatarPreview"], Value::Null);

                assert_eq!(
                    *requested.lock().unwrap(),
                    vec![url_2.to_owned(), fail_url.to_owned(), url_4.to_owned()]
                );
                server.await.unwrap();
            });
        }

        #[test]
        fn mid_request_account_or_service_switch_does_not_overwrite_new_profile() {
            let mut f = Fixture::new();
            let runtime = tokio::runtime::Runtime::new().unwrap();
            runtime.block_on(async {
                // Subtest 1: Account switch mid-load().
                let (listener_a, url_a) = bind_server().await;
                let user_a = Uuid::new_v4().to_string();
                let user_b = Uuid::new_v4().to_string();
                sign_in_as(&mut f, &user_a, &url_a, json!({"full_name": "Account A"}));

                let load_thread =
                    std::thread::spawn(|| tokio::runtime::Runtime::new().unwrap().block_on(load()));

                let (socket, _) = listener_a.accept().await.unwrap();
                let mut socket = BufReader::new(socket);
                assert_eq!(read_request(&mut socket).await.0, "GET /v2/instance");
                respond(socket, 200, &full_capabilities()).await;

                let (socket, _) = listener_a.accept().await.unwrap();
                let mut socket = BufReader::new(socket);
                assert_eq!(read_request(&mut socket).await.0, "GET /v2/profile");

                // Switch active account while GET /v2/profile is in flight.
                sign_in_as(&mut f, &user_b, &url_a, json!({"full_name": "Account B"}));
                let account_b_profile =
                    json!({"displayName": "Account B Protected", "revision": "rev-b"});
                db::set(&f.db, "accountProfile", &account_b_profile).unwrap();

                respond(
                    socket,
                    200,
                    &json!({
                        "displayName": "Account A Remote",
                        "jobRole": null,
                        "avatarUrl": null,
                        "avatarData": null,
                        "source": "user",
                        "revision": "rev-a"
                    }),
                )
                .await;

                let err = finish_thread(load_thread).await.unwrap_err();
                assert_eq!(err, ACCOUNT_CHANGED);
                assert_eq!(
                    db::get(&db::open().unwrap(), "accountProfile").unwrap(),
                    account_b_profile
                );

                // Subtest 2: Service switch mid-save_confirmed().
                let (listener_s1, url_s1) = bind_server().await;
                let url_s2 = "http://127.0.0.1:9";
                sign_in_as(&mut f, &user_a, &url_s1, json!({"full_name": "Service 1"}));

                let save_thread =
                    std::thread::spawn(|| {
                        tokio::runtime::Runtime::new().unwrap().block_on(save_confirmed(
                        json!({"displayName": "Service 1 Edit", "expectedRevision": "rev-1"}),
                    ))
                    });

                let (socket, _) = listener_s1.accept().await.unwrap();
                let mut socket = BufReader::new(socket);
                assert_eq!(read_request(&mut socket).await.0, "GET /v2/instance");
                respond(socket, 200, &full_capabilities()).await;

                let (socket, _) = listener_s1.accept().await.unwrap();
                let mut socket = BufReader::new(socket);
                assert_eq!(read_request(&mut socket).await.0, "PUT /v2/profile");

                // Switch active service while PUT /v2/profile is in flight.
                sign_in_as(&mut f, &user_a, url_s2, json!({"full_name": "Service 2"}));
                let service_2_profile =
                    json!({"displayName": "Service 2 Protected", "revision": "rev-s2"});
                db::set(&f.db, "accountProfile", &service_2_profile).unwrap();

                respond(socket, 200, &json!({"revision": "rev-2"})).await;

                let err = finish_thread(save_thread).await.unwrap_err();
                assert_eq!(err, ACCOUNT_CHANGED);
                assert_eq!(
                    db::get(&db::open().unwrap(), "accountProfile").unwrap(),
                    service_2_profile
                );
            });
        }

        #[test]
        fn details_supported_matches_between_load_and_save() {
            let mut f = Fixture::new();
            let runtime = tokio::runtime::Runtime::new().unwrap();
            runtime.block_on(async {
                let (listener, url) = bind_server().await;
                let owner = Uuid::new_v4().to_string();
                sign_in_as(&mut f, &owner, &url, json!({"full_name": "Alex"}));

                let no_conditional_save = json!({
                    "version": 1,
                    "onboarding": 1,
                    "profile": {"version": 2, "conditionalSave": 0},
                    "auth": {"password": true, "github": true, "magicLink": true}
                });
                let no_onboarding = json!({
                    "version": 1,
                    "onboarding": 0,
                    "profile": {"version": 2, "conditionalSave": 1},
                    "auth": {"password": true, "github": true, "magicLink": true}
                });

                let server = tokio::spawn(serve(
                    listener,
                    vec![
                        (
                            "GET /v2/instance",
                            Value::Null,
                            200,
                            no_conditional_save.clone(),
                        ),
                        (
                            "GET /v2/profile",
                            Value::Null,
                            200,
                            json!({
                                "displayName": "Alex",
                                "jobRole": null,
                                "avatarUrl": null,
                                "avatarData": null,
                                "source": "user",
                                "revision": "rev-1"
                            }),
                        ),
                        (
                            "GET /v2/instance",
                            Value::Null,
                            200,
                            no_conditional_save.clone(),
                        ),
                        (
                            "PUT /v2/profile",
                            json!({
                                "displayName": "Alex",
                                "jobRole": null,
                                "avatarUrl": null,
                                "avatarData": null,
                                "source": "user"
                            }),
                            200,
                            json!({"revision": "rev-2"}),
                        ),
                        ("GET /v2/instance", Value::Null, 200, no_conditional_save),
                        ("GET /v2/instance", Value::Null, 200, no_onboarding.clone()),
                        ("GET /v2/instance", Value::Null, 200, no_onboarding),
                    ],
                ));

                // When conditionalSave != 1: load() and save() both report detailsSupported: false,
                // and save_confirmed() rejects.
                let loaded = load().await.unwrap();
                assert_eq!(loaded["detailsSupported"], false);

                let saved = save_scoped(json!({"displayName": "Alex"}), None)
                    .await
                    .unwrap();
                assert_eq!(saved["detailsSupported"], false);

                let confirmed_err = save_confirmed(json!({
                    "displayName": "Alex",
                    "expectedRevision": "rev-2"
                }))
                .await
                .unwrap_err();
                assert!(confirmed_err.contains("does not support profile edits yet"));

                // When onboarding != 1: load() reports detailsSupported: false, and save_confirmed() rejects.
                let loaded_no_onboarding = load().await.unwrap();
                assert_eq!(loaded_no_onboarding["detailsSupported"], false);

                let confirmed_err = save_confirmed(json!({
                    "displayName": "Alex",
                    "expectedRevision": "rev-2"
                }))
                .await
                .unwrap_err();
                assert!(confirmed_err.contains("does not support profile edits yet"));

                server.await.unwrap();
            });
        }
    }
}
