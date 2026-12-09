//! A stub aura-gateway, a fake database and the app wired to them.

use async_trait::async_trait;
use aura_api::accounts::Accounts;
use aura_api::auth::{Authenticator, GatewayIdentity, ZosUserId};
use aura_api::blob::BlobStore;
use aura_api::config::GatewayConfig;
use aura_api::devices::MemoryDevices;
use aura_api::routes::{router, RouterOptions};
use aura_api::state::AppState;
use aura_db::{DbError, Tenant, Uuid};
use axum::body::Body;
use axum::http::{header, HeaderMap, Request, StatusCode};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tower::ServiceExt;

/// The token the stub gateway accepts, and the user it names.
pub const GOOD_TOKEN: &str = "good-token";
pub const USER: &str = "zos-user-1";
/// A second accepted token, and its user.
pub const OTHER_TOKEN: &str = "other-token";
pub const OTHER_USER: &str = "zos-user-2";

/// A stub of aura-gateway's `GET /v1/auth/me` and `GET /health`, counting
/// sign-in checks.
pub struct StubGateway {
    pub origin: String,
    pub checks: Arc<AtomicUsize>,
}

impl StubGateway {
    pub async fn start() -> Self {
        let checks = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&checks);
        let me = move |headers: HeaderMap| {
            counter.fetch_add(1, Ordering::SeqCst);
            async move {
                let auth = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok());
                match auth {
                    Some(value) if value == format!("Bearer {GOOD_TOKEN}") => {
                        (StatusCode::OK, Json(json!({ "user_id": USER })))
                    }
                    Some(value) if value == format!("Bearer {OTHER_TOKEN}") => {
                        (StatusCode::OK, Json(json!({ "user_id": OTHER_USER })))
                    }
                    Some("Bearer broken") => (StatusCode::BAD_GATEWAY, Json(json!({}))),
                    Some("Bearer blank") => (StatusCode::OK, Json(json!({ "user_id": "" }))),
                    _ => (
                        StatusCode::UNAUTHORIZED,
                        Json(json!({ "error": { "code": "UNAUTHORIZED" } })),
                    ),
                }
            }
        };
        let app = Router::new()
            .route("/v1/auth/me", get(me))
            .route("/health", get(|| async { Json(json!({ "status": "ok" })) }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { origin, checks }
    }

    pub fn identity(&self) -> GatewayIdentity {
        identity_at(&self.origin)
    }
}

pub fn identity_at(origin: &str) -> GatewayIdentity {
    GatewayIdentity::new(&GatewayConfig {
        url: origin.to_string(),
        timeout: Duration::from_secs(5),
    })
    .unwrap()
}

/// An in-memory [`Accounts`]: tenants by zOS id, and a switch to make the
/// database "down".
#[derive(Default)]
pub struct FakeAccounts {
    pub tenants: Mutex<HashMap<String, Tenant>>,
    pub down: bool,
}

impl FakeAccounts {
    fn fail(&self) -> Result<(), DbError> {
        if self.down {
            return Err(DbError::Connect {
                target: "the test database".to_string(),
                why: "down".to_string(),
            });
        }
        Ok(())
    }
}

#[async_trait]
impl Accounts for FakeAccounts {
    async fn sign_in(&self, user: &ZosUserId) -> Result<Tenant, DbError> {
        self.fail()?;
        let mut tenants = self.tenants.lock().unwrap();
        let tenant = tenants.entry(user.to_string()).or_insert(Tenant {
            org_id: Uuid::now_v7(),
            user_id: Uuid::now_v7(),
        });
        Ok(*tenant)
    }

    async fn find(&self, user: &ZosUserId) -> Result<Option<Tenant>, DbError> {
        self.fail()?;
        Ok(self.tenants.lock().unwrap().get(user.as_str()).copied())
    }

    async fn ping(&self) -> Result<(), DbError> {
        self.fail()
    }
}

/// The app over `identity` and `accounts`, trusting a sign-in for a minute.
pub fn app(identity: GatewayIdentity, accounts: Arc<FakeAccounts>) -> Router {
    app_with_uploads(identity, accounts, None)
}

/// [`app`], keeping uploads in `uploads`, as the server does.
pub fn app_with_uploads(
    identity: GatewayIdentity,
    accounts: Arc<FakeAccounts>,
    uploads: Option<Arc<BlobStore>>,
) -> Router {
    app_on(identity, accounts, uploads, aura_api::uploads::FILE_LIMIT)
}

/// [`app_with_uploads`], taking files up to `file_limit`.
pub fn app_on(
    identity: GatewayIdentity,
    accounts: Arc<FakeAccounts>,
    uploads: Option<Arc<BlobStore>>,
    file_limit: usize,
) -> Router {
    let state = AppState {
        authenticator: Arc::new(Authenticator::new(
            Box::new(identity),
            Duration::from_secs(60),
        )),
        accounts,
        devices: Arc::new(MemoryDevices::default()),
        uploads,
        file_limit,
    };
    let options = RouterOptions {
        request_timeout: Duration::from_secs(10),
        cors_origins: vec!["https://app.aura.ai".to_string()],
    };
    router(state, &options)
}

/// Send `method uri` with an optional bearer token; the status, the
/// headers and the JSON body (`Null` when there is none).
pub async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
) -> (StatusCode, HeaderMap, Value) {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, 1 << 20).await.unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (parts.status, parts.headers, json)
}
