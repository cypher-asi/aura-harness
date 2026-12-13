use super::*;
use crate::{CLIENT_ID, DEVICE_REDIRECT, SCOPE};
use axum::extract::{Form, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use jsonwebtoken::{encode, EncodingKey, Header};
use serde_json::json;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const PEM: &[u8] = include_bytes!("fixtures/test_rsa.pem");
const JWKS: &str = include_str!("fixtures/test_jwks.json");
const ACCOUNT: &str = "acct-1";

#[derive(Default)]
struct Fixture {
    base: String,
    nonce: String,
    forms: Vec<HashMap<String, String>>,
    deny_poll: bool,
}

type Shared = Arc<Mutex<Fixture>>;

fn id_token(fixture: &Fixture, nonce: Option<&str>) -> String {
    let mut header = Header::new(jsonwebtoken::Algorithm::RS256);
    header.kid = Some("test-key".into());
    let mut claims = json!({
        "iss": fixture.base,
        "aud": CLIENT_ID,
        "sub": "user-sub",
        "email": "alice@example.com",
        "exp": Utc::now().timestamp() + 600,
        crate::AUTH_CLAIM: {
            "chatgpt_plan_type": "pro",
            "chatgpt_account_id": ACCOUNT,
        },
    });
    if let Some(nonce) = nonce {
        claims["nonce"] = json!(nonce);
    }
    encode(&header, &claims, &EncodingKey::from_rsa_pem(PEM).unwrap()).unwrap()
}

async fn metadata(State(s): State<Shared>) -> Json<Value> {
    let base = s.lock().unwrap().base.clone();
    Json(json!({
        "issuer": base,
        "jwks_uri": format!("{base}/jwks"),
        "revocation_endpoint": format!("{base}/revoke"),
    }))
}

async fn jwks() -> Json<Value> {
    Json(serde_json::from_str(JWKS).unwrap())
}

async fn token(
    State(s): State<Shared>,
    Form(form): Form<HashMap<String, String>>,
) -> (axum::http::StatusCode, Json<Value>) {
    let mut fixture = s.lock().unwrap();
    fixture.forms.push(form.clone());
    let nonce = fixture.nonce.clone();
    let nonce = if nonce.is_empty() { None } else { Some(nonce) };
    match form["grant_type"].as_str() {
        "authorization_code" => (
            axum::http::StatusCode::OK,
            Json(json!({
                "access_token": "access-1",
                "refresh_token": "refresh-1",
                "id_token": id_token(&fixture, nonce.as_deref()),
                "scope": SCOPE,
                "token_type": "Bearer",
                "expires_in": 3600,
            })),
        ),
        _ if form["refresh_token"] == "revoked" => (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_grant"})),
        ),
        _ if form["refresh_token"] == "flaky" => {
            (axum::http::StatusCode::SERVICE_UNAVAILABLE, Json(json!({})))
        }
        _ if form["refresh_token"] == "keep" => (
            axum::http::StatusCode::OK,
            Json(json!({
                "access_token": "access-2",
                "id_token": id_token(&fixture, None),
                "token_type": "bearer",
                "expires_in": "3600",
            })),
        ),
        _ => (
            axum::http::StatusCode::OK,
            Json(json!({
                "access_token": "access-2",
                "refresh_token": "refresh-2",
                "id_token": id_token(&fixture, None),
                "token_type": "bearer",
                "expires_in": 3600,
            })),
        ),
    }
}

async fn user_code() -> Json<Value> {
    Json(json!({
        "device_auth_id": "dev-1",
        "user_code": "ABCD-EFGH",
        "interval": "5",
    }))
}

async fn device_token(State(s): State<Shared>) -> (axum::http::StatusCode, Json<Value>) {
    if s.lock().unwrap().deny_poll {
        return (axum::http::StatusCode::NOT_FOUND, Json(json!({})));
    }
    (
        axum::http::StatusCode::OK,
        Json(json!({
            "authorization_code": "device-code",
            "code_verifier": "verifier-from-device",
        })),
    )
}

async fn serve() -> (ChatgptProvider, Shared) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let shared: Shared = Arc::new(Mutex::new(Fixture {
        base: base.clone(),
        ..Fixture::default()
    }));
    let app = Router::new()
        .route("/.well-known/openid-configuration", get(metadata))
        .route("/jwks", get(jwks))
        .route("/oauth/token", post(token))
        .route("/api/accounts/deviceauth/usercode", post(user_code))
        .route("/api/accounts/deviceauth/token", post(device_token))
        .with_state(shared.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (ChatgptProvider::fixture(&base).unwrap(), shared)
}

fn account(subject: &str) -> LinkedAccount {
    LinkedAccount {
        id: "link-1".into(),
        provider: ProviderKind::Chatgpt,
        owner: aura_core_auth::Owner::Local,
        subject: subject.into(),
        label: "alice@example.com".into(),
        client_id: CLIENT_ID.into(),
        plan_enabled: true,
        expires_at: Utc::now(),
        created_at: Utc::now(),
        status: aura_core_auth::LinkStatus::Active,
        plan: None,
        token_tail: None,
    }
}

fn tokens(refresh: &str) -> OAuthTokens {
    OAuthTokens {
        access_token: "old".into(),
        refresh_token: Some(refresh.into()),
        id_token: None,
        scope: SCOPE.into(),
        expires_at: Utc::now(),
        issued_at: None,
    }
}

fn callback(request: &AuthorizationRequest) -> CallbackParams {
    CallbackParams {
        code: Some("code-1".into()),
        state: request.state.clone(),
        client_id: None,
        error: None,
    }
}

#[test]
fn fixture_rejects_non_loopback() {
    assert!(ChatgptProvider::fixture("https://auth.openai.com").is_err());
    assert!(ChatgptProvider::fixture("http://localhost:1").is_err());
}

#[test]
fn authorization_url_uses_the_codex_client() {
    let provider = ChatgptProvider::new();
    let request = aura_auth_kit::new_attempt(
        provider.client_id(Some("old-client")),
        "http://127.0.0.1:1455/auth/callback".into(),
        None,
    );
    let url = url::Url::parse(&provider.authorization_url(&request).unwrap()).unwrap();
    let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
    assert_eq!(url.path(), "/oauth/authorize");
    assert_eq!(query["client_id"], CLIENT_ID);
    assert_eq!(query["code_challenge_method"], "S256");
    assert_eq!(query["code_challenge"], request.code_challenge);
    assert_eq!(query["originator"], ORIGINATOR);
    assert_eq!(query["codex_cli_simplified_flow"], "true");
    assert_eq!(query["id_token_add_organizations"], "true");
    assert!(!query.contains_key("code_verifier"));
    assert_eq!(provider.redirect().loopback.unwrap().ports, REDIRECT_PORTS);
}

#[tokio::test]
async fn exchange_verifies_identity_and_plan() {
    let (provider, shared) = serve().await;
    let request = aura_auth_kit::new_attempt(
        provider.client_id(None),
        "http://127.0.0.1:1455/auth/callback".into(),
        None,
    );
    shared.lock().unwrap().nonce = request.nonce.clone();
    let grant = provider
        .exchange(&request, &callback(&request))
        .await
        .unwrap();
    assert_eq!(grant.client_id, CLIENT_ID);
    assert_eq!(grant.subject.as_deref(), Some(ACCOUNT));
    assert_eq!(grant.label.as_deref(), Some("alice@example.com"));
    assert!(grant.plan_enabled);
    assert_eq!(
        provider.plan_tier(&grant.tokens).await.as_deref(),
        Some("Pro")
    );
    let credential = provider.credential(&grant.tokens);
    assert_eq!(
        credential
            .headers
            .iter()
            .find(|(name, _)| name == CHATGPT_ACCOUNT_HEADER)
            .map(|(_, value)| value.as_str()),
        Some(ACCOUNT)
    );
    assert!(credential
        .headers
        .iter()
        .any(|(name, _)| name == "originator"));
    let codex = format!("{ORIGINATOR}/{}", aura_core_auth::codex_client_version());
    assert_eq!(user_agent(), codex);
    assert!(credential
        .headers
        .iter()
        .any(|(name, value)| name == "User-Agent" && *value == codex));
    let form = shared.lock().unwrap().forms[0].clone();
    assert_eq!(form["client_id"], CLIENT_ID);
    assert_eq!(form["code_verifier"], request.code_verifier);
    assert_eq!(form["redirect_uri"], request.redirect_uri);
}

#[tokio::test]
async fn exchange_accepts_a_token_without_a_nonce_and_rejects_a_wrong_one() {
    let (provider, shared) = serve().await;
    let request = aura_auth_kit::new_attempt(provider.client_id(None), "http://x".into(), None);
    let grant = provider
        .exchange(&request, &callback(&request))
        .await
        .unwrap();
    assert_eq!(grant.subject.as_deref(), Some(ACCOUNT));

    shared.lock().unwrap().nonce = "other".into();
    let err = provider
        .exchange(&request, &callback(&request))
        .await
        .unwrap_err();
    assert!(matches!(err, AuthError::Invalid(_)), "{err:?}");
}

#[tokio::test]
async fn refresh_rotates_keeps_a_missing_token_and_classifies_failures() {
    let (provider, _shared) = serve().await;
    let grant = provider
        .refresh(&account(ACCOUNT), &tokens("refresh-1"))
        .await
        .unwrap();
    assert_eq!(grant.tokens.access_token, "access-2");
    assert_eq!(grant.tokens.refresh_token.as_deref(), Some("refresh-2"));
    assert_eq!(grant.tokens.scope, SCOPE, "scope carried over when omitted");

    let kept = provider
        .refresh(&account(ACCOUNT), &tokens("keep"))
        .await
        .unwrap();
    assert_eq!(kept.tokens.refresh_token.as_deref(), Some("keep"));

    let err = provider
        .refresh(&account("someone-else"), &tokens("refresh-1"))
        .await
        .unwrap_err();
    assert!(matches!(err, AuthError::ReauthRequired(_)), "{err:?}");
    let err = provider
        .refresh(&account(ACCOUNT), &tokens("revoked"))
        .await
        .unwrap_err();
    assert!(matches!(err, AuthError::ReauthRequired(_)), "{err:?}");
    let err = provider
        .refresh(&account(ACCOUNT), &tokens("flaky"))
        .await
        .unwrap_err();
    assert!(matches!(err, AuthError::Unavailable(_)), "{err:?}");
}

#[tokio::test]
async fn refresh_of_a_dynamic_client_asks_for_a_new_sign_in() {
    let provider = ChatgptProvider::new();
    let mut link = account(ACCOUNT);
    link.client_id = "dynamic_agent_client".into();
    let err = provider
        .refresh(&link, &tokens("refresh-1"))
        .await
        .unwrap_err();
    assert!(matches!(err, AuthError::ReauthRequired(_)), "{err:?}");
}

#[tokio::test]
async fn device_code_exchanges_when_approved_and_waits_while_pending() {
    let (provider, shared) = serve().await;
    let login = provider.start_device(CLIENT_ID).await.unwrap();
    assert_eq!(login.user_code, "ABCD-EFGH");
    assert!(login.verification_url.ends_with("/codex/device"));
    assert!(provider.poll_device(&login).await.unwrap().is_some());

    shared.lock().unwrap().deny_poll = true;
    assert!(provider.poll_device(&login).await.unwrap().is_none());
    shared.lock().unwrap().deny_poll = false;

    let grant = provider.complete_device(&login).await.unwrap();
    assert_eq!(grant.subject.as_deref(), Some(ACCOUNT));
    let form = shared.lock().unwrap().forms.last().unwrap().clone();
    assert_eq!(form["redirect_uri"], DEVICE_REDIRECT);
    assert_eq!(form["code_verifier"], "verifier-from-device");
    assert_eq!(form["code"], "device-code");
}
