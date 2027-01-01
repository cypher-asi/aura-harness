use super::*;
use crate::{CLIENT_ID, SCOPE};
use axum::extract::Form;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

type Seen = Arc<Mutex<Vec<HashMap<String, String>>>>;

async fn serve() -> (GrokProvider, Seen) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let seen: Seen = Arc::default();
    let app = Router::new()
        .route("/oauth2/token", token_route(seen.clone()))
        .route("/oauth2/userinfo", get(userinfo_route))
        .route("/billing", get(billing_route));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (GrokProvider::fixture(&base).unwrap(), seen)
}

fn token_route(seen: Seen) -> axum::routing::MethodRouter {
    post(move |Form(form): Form<HashMap<String, String>>| {
        let seen = seen.clone();
        async move {
            seen.lock().unwrap().push(form.clone());
            if form.get("refresh_token").map(String::as_str) == Some("revoked") {
                return (
                    axum::http::StatusCode::BAD_REQUEST,
                    Json(json!({"error":"invalid_grant"})),
                );
            }
            (
                axum::http::StatusCode::OK,
                Json(json!({
                    "access_token": "grok-access-1",
                    "refresh_token": "grok-refresh-1",
                    "expires_in": 3600,
                    "scope": SCOPE,
                })),
            )
        }
    })
}

async fn userinfo_route(
    headers: axum::http::HeaderMap,
) -> (axum::http::StatusCode, Json<serde_json::Value>) {
    if headers["authorization"] != "Bearer grok-access-1" {
        return (axum::http::StatusCode::UNAUTHORIZED, Json(json!({})));
    }
    (
        axum::http::StatusCode::OK,
        Json(json!({"sub": "user-42", "email": "ada@example.com"})),
    )
}

async fn billing_route(headers: axum::http::HeaderMap) -> Json<serde_json::Value> {
    assert_eq!(headers["x-grok-client-version"], "1.0.13");
    assert_eq!(headers["x-grok-client-identifier"], "aura");
    Json(json!({"subscriptionTier": "super_grok", "creditUsagePercent": 26.0}))
}

fn request() -> AuthorizationRequest {
    AuthorizationRequest {
        client_id: CLIENT_ID.into(),
        redirect_uri: "http://127.0.0.1:9/callback".into(),
        state: "state".into(),
        nonce: "nonce".into(),
        code_verifier: "verifier".into(),
        code_challenge: "challenge".into(),
        login_hint: None,
    }
}

#[tokio::test]
async fn exchange_links_the_account_userinfo_names() {
    let (provider, seen) = serve().await;
    let grant = provider
        .exchange(
            &request(),
            &CallbackParams {
                code: Some("code-1".into()),
                state: "state".into(),
                ..CallbackParams::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(grant.subject.as_deref(), Some("user-42"));
    assert_eq!(grant.label.as_deref(), Some("ada@example.com"));
    assert!(grant.plan_enabled);
    let mut old = grant.tokens.clone();
    old.scope = "openid grok-cli:access".into();
    assert!(matches!(
        provider.grant(CLIENT_ID, old).await,
        Err(AuthError::ReauthRequired(_))
    ));
    let headers = provider.credential(&grant.tokens).headers;
    assert!(headers.contains(&("x-grok-client-version".into(), "1.0.13".into())));
    assert!(headers.contains(&("x-grok-client-identifier".into(), "aura".into())));
    assert_eq!(seen.lock().unwrap()[0]["grant_type"], "authorization_code");
    assert_eq!(
        provider.plan_tier(&grant.tokens).await.as_deref(),
        Some("Super Grok")
    );
}

#[tokio::test]
async fn refresh_keeps_the_same_account() {
    let (provider, _) = serve().await;
    let account = LinkedAccount {
        id: "l".into(),
        provider: ProviderKind::Grok,
        owner: aura_core_auth::Owner::Local,
        subject: "user-42".into(),
        label: "ada@example.com".into(),
        client_id: CLIENT_ID.into(),
        plan_enabled: true,
        expires_at: Utc::now(),
        created_at: Utc::now(),
        status: aura_core_auth::LinkStatus::Active,
        plan: None,
        token_tail: None,
    };
    let tokens = OAuthTokens {
        access_token: "old".into(),
        refresh_token: Some("grok-refresh-1".into()),
        id_token: None,
        scope: SCOPE.into(),
        expires_at: Utc::now(),
        issued_at: None,
    };
    let grant = provider.refresh(&account, &tokens).await.unwrap();
    assert_eq!(grant.tokens.access_token, "grok-access-1");
}

#[test]
fn authorization_url_carries_pkce_and_referrer() {
    let url = GrokProvider::new().authorization_url(&request()).unwrap();
    assert!(url.contains("code_challenge=challenge"));
    assert!(url.contains("referrer=aura"));
    assert!(url.contains("grok-cli%3Aaccess") && url.contains("api%3Aaccess"));
    assert!(!url.contains("workspaces") && !url.contains("conversations"));
}

#[test]
fn fixture_refuses_a_non_loopback_origin() {
    assert!(GrokProvider::fixture("https://auth.x.ai").is_err());
}

#[tokio::test]
async fn grok_rejects_unidentified_login() {
    let (provider, _) = serve().await;
    let token = OAuthTokens {
        access_token: "synthetic-missing-user".into(),
        refresh_token: Some("synthetic".into()),
        id_token: None,
        scope: SCOPE.into(),
        expires_at: Utc::now(),
        issued_at: None,
    };
    assert!(
        provider.grant(CLIENT_ID, token).await.is_err(),
        "userinfo rejection still produced a usable grant"
    );
}
