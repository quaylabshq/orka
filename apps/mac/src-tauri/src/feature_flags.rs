use crate::{db, desktop_usage, host};
use reqwest::{Method, RequestBuilder, StatusCode};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{sync::LazyLock, time::Duration};

static CLIENT: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .ok()
});

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FlagScope {
    account_id: String,
    service_origin: String,
    project_id: Option<String>,
}

impl FlagScope {
    fn current(&self) -> bool {
        db::matches_cloud_account(&self.account_id, &self.service_origin).unwrap_or(false)
            && !desktop_usage::opted_out(true)
    }

    fn request(&self, method: Method, path: &str) -> Option<RequestBuilder> {
        if !self.current() || db::validate_url(&self.service_origin).is_err() {
            return None;
        }
        let token = host::get()
            .tokens()
            .fresh_token(&self.account_id, &self.service_origin)
            .ok()??;
        if !self.current() {
            return None;
        }
        Some(
            CLIENT
                .as_ref()?
                .request(
                    method,
                    format!("{}{path}", self.service_origin.trim_end_matches('/')),
                )
                .bearer_auth(token),
        )
    }
}

#[tauri::command]
pub(crate) async fn read_feature_flags(
    window: tauri::WebviewWindow,
    scope: FlagScope,
) -> Option<Value> {
    if window.label() != "main" {
        return None;
    }
    read_flags(scope).await
}

async fn read_flags(scope: FlagScope) -> Option<Value> {
    let mut request = scope.request(Method::GET, "/v2/flags")?;
    if let Some(project_id) = &scope.project_id {
        request = request.query(&[("projectId", project_id)]);
    }
    let response = request.send().await.ok()?.error_for_status().ok()?;
    let flags: Value = response.json().await.ok()?;
    scope.current().then(|| flags["flags"].clone())
}

#[tauri::command]
pub(crate) async fn record_flag_exposure(
    window: tauri::WebviewWindow,
    scope: FlagScope,
    flag: String,
    variant: String,
) -> bool {
    window.label() == "main" && expose_flag(scope, flag, variant).await
}

async fn expose_flag(scope: FlagScope, flag: String, variant: String) -> bool {
    let Some(request) = scope.request(Method::POST, "/v2/flags/exposure") else {
        return false;
    };
    request
        .json(&json!({
            "flag": flag,
            "variant": variant,
            "source": "desktop",
            "projectId": scope.project_id.unwrap_or_default(),
        }))
        .send()
        .await
        .is_ok_and(|response| response.status() == StatusCode::NO_CONTENT)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::test_http::{read_head, respond};
    use crate::tests::Fixture;
    use tokio::io::{AsyncReadExt, BufReader};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn flags_send_authenticated_project_reads_and_exposures_only_for_the_current_account() {
        let fixture = Fixture::new();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let project = fixture.project["id"].as_str().unwrap().to_owned();
        let account = db::get(&fixture.db, "user")
            .unwrap()
            .as_str()
            .unwrap()
            .to_owned();
        db::set(&fixture.db, "config", &json!({ "apiUrl": origin })).unwrap();
        crate::test_support::install_memory_keychain();
        crate::auth::test_session(&json!({
            "user": { "id": account },
            "access_token": "flag-fixture",
            "refresh_token": "flag-fixture-refresh",
        }))
        .unwrap();
        let scope = || FlagScope {
            account_id: account.clone(),
            service_origin: origin.clone(),
            project_id: Some(project.clone()),
        };
        assert!(read_flags(FlagScope {
            account_id: uuid::Uuid::new_v4().to_string(),
            ..scope()
        })
        .await
        .is_none());
        let expected = project.clone();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = BufReader::new(stream);
            let (route, headers) = read_head(&mut socket).await;
            assert_eq!(route, format!("GET /v2/flags?projectId={expected}"));
            assert!(headers
                .iter()
                .any(|(name, value)| name == "authorization" && value == "Bearer flag-fixture"));
            respond(
                socket,
                200,
                &json!({ "flags": { "default_sharing_policy": "treatment" } }),
            )
            .await;

            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = BufReader::new(stream);
            let (route, headers) = read_head(&mut socket).await;
            assert_eq!(route, "POST /v2/flags/exposure");
            assert!(headers
                .iter()
                .any(|(name, value)| name == "authorization" && value == "Bearer flag-fixture"));
            let length = headers
                .iter()
                .find(|(name, _)| name == "content-length")
                .unwrap()
                .1
                .parse::<usize>()
                .unwrap();
            let mut body = vec![0; length];
            socket.read_exact(&mut body).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap(),
                json!({
                    "flag": "default_sharing_policy",
                    "variant": "treatment",
                    "source": "desktop",
                    "projectId": expected,
                })
            );
            respond(socket, 204, &Value::Null).await;
        });
        assert_eq!(
            read_flags(scope()).await,
            Some(json!({ "default_sharing_policy": "treatment" }))
        );
        assert!(expose_flag(scope(), "default_sharing_policy".into(), "treatment".into()).await);
        server.await.unwrap();
        db::set(&db::open().unwrap(), crate::settings::OPT_OUT, &json!(true)).unwrap();
        assert!(read_flags(scope()).await.is_none());
        assert!(!expose_flag(scope(), "default_sharing_policy".into(), "treatment".into()).await);
    }
}
