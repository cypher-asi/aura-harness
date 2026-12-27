//! A stub zauth, a fake database and the app wired to them.

use async_trait::async_trait;
use aura_api::accounts::Accounts;
use aura_api::auth::{Authenticator, ZauthIdentity, ZosUserId};
use aura_api::blob::BlobStore;
use aura_api::config::{ZauthConfig, DEFAULT_ZAUTH_AUDIENCE, DEFAULT_ZAUTH_ISSUER};
use aura_api::devices::MemoryDevices;
use aura_api::hub_auth::{HubAuth, HubSigner, MemoryHubGrants};
use aura_api::notes::MemoryNotes;
use aura_api::routes::{router, RouterOptions};
use aura_api::state::AppState;
use aura_db::{DbError, Tenant, Uuid};
use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, Request, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tower::ServiceExt;

/// The key id the stub zauth publishes its key under.
pub const KID: &str = "key_epoch_1";
/// The seed of the stub zauth's signing key.
pub const ZAUTH_SEED: u8 = 7;

/// A token the stub zauth signed for [`USER`], valid until 2100, and its
/// payload: Ed25519 signatures are deterministic, so
/// `fixed_tokens_are_signed_by_the_stub_key` re-signs it to the same text.
pub const GOOD_TOKEN: &str = "eyJhbGciOiJFZERTQSIsInR5cCI6IkpXVCIsImtpZCI6ImtleV9lcG9jaF8xIn0.eyJpc3MiOiJodHRwczovL3phdXRoLnplcm8udGVjaCIsInN1YiI6IjZmMWMwZDVlLTAwMDAtNDAwMC04MDAwLTAwMDAwMDAwMDAwMSIsImF1ZCI6WyJ6ZXJvLXZhdWx0Il0sImV4cCI6NDEwMjQ0NDgwMCwibmJmIjoxNzAwMDAwMDAwLCJpYXQiOjE3MDAwMDAwMDB9.yZjO92I2Sm61kWDs-_LHIqEv0CBzS9D__OTDkeMxpPxlWrjL86AEsaxK7g9T0JDgiU7zXjfYHqg7OBaCN95IAA";
pub const USER: &str = "6f1c0d5e-0000-4000-8000-000000000001";
/// A second token, for [`OTHER_USER`].
pub const OTHER_TOKEN: &str = "eyJhbGciOiJFZERTQSIsInR5cCI6IkpXVCIsImtpZCI6ImtleV9lcG9jaF8xIn0.eyJpc3MiOiJodHRwczovL3phdXRoLnplcm8udGVjaCIsInN1YiI6IjZmMWMwZDVlLTAwMDAtNDAwMC04MDAwLTAwMDAwMDAwMDAwMiIsImF1ZCI6WyJ6ZXJvLXZhdWx0Il0sImV4cCI6NDEwMjQ0NDgwMCwibmJmIjoxNzAwMDAwMDAwLCJpYXQiOjE3MDAwMDAwMDB9.OBIGzVcGCEfNLnkQvfFuZkNKTBr0jn2HwFoDaQuv_339RhRI488ePmw1RSRyE-D2yIVVkvN31ocrimXH1typDw";
pub const OTHER_USER: &str = "6f1c0d5e-0000-4000-8000-000000000002";

/// The header and payload [`GOOD_TOKEN`] signs.
pub const GOOD_HEADER: &str = r#"{"alg":"EdDSA","typ":"JWT","kid":"key_epoch_1"}"#;
pub const GOOD_CLAIMS: &str = r#"{"iss":"https://zauth.zero.tech","sub":"6f1c0d5e-0000-4000-8000-000000000001","aud":["zero-vault"],"exp":4102444800,"nbf":1700000000,"iat":1700000000}"#;

/// `header.claims.signature`, signed with the key from `seed`.
pub fn sign_raw(seed: u8, header: &str, claims: &str) -> String {
    let signed = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(header),
        URL_SAFE_NO_PAD.encode(claims)
    );
    let signature = SigningKey::from_bytes(&[seed; 32]).sign(signed.as_bytes());
    format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
}

/// An EdDSA token for `claims`, under key id `kid`, signed with `seed`.
pub fn sign(seed: u8, kid: &str, claims: &Value) -> String {
    let header = json!({ "alg": "EdDSA", "typ": "JWT", "kid": kid });
    sign_raw(seed, &header.to_string(), &claims.to_string())
}

/// Claims zauth would issue now for `sub`: 15 minutes.
pub fn claims_for(sub: &str) -> Value {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    json!({
        "iss": DEFAULT_ZAUTH_ISSUER,
        "sub": sub,
        "aud": [DEFAULT_ZAUTH_AUDIENCE],
        "iat": now,
        "nbf": now,
        "exp": now + 900,
        "jti": Uuid::now_v7().to_string(),
        "session_id": Uuid::now_v7().to_string(),
    })
}

/// A token the stub zauth signs for `sub` in ZID session `session`,
/// issued `age_secs` ago.
pub fn token_for(sub: &str, session: &str, age_secs: u64) -> String {
    let mut claims = claims_for(sub);
    let issued = claims["iat"].as_u64().unwrap() - age_secs;
    claims["iat"] = json!(issued);
    claims["nbf"] = json!(issued);
    claims["session_id"] = json!(session);
    sign(ZAUTH_SEED, KID, &claims)
}

/// What the stub zauth publishes and answers, and how often it was asked.
#[derive(Default)]
pub struct ZauthState {
    /// Key ids and the seeds of their keys, as published.
    pub keys: Mutex<Vec<(String, u8)>>,
    /// Users whose sessions introspect as inactive.
    pub signed_out: Mutex<HashSet<String>>,
    /// When set, introspection answers 500.
    pub broken: AtomicBool,
    pub key_fetches: AtomicUsize,
    pub introspections: AtomicUsize,
}

/// A stub of zauth's `GET /.well-known/jwks.json` and
/// `POST /v1/auth/introspect`.
pub struct StubZauth {
    pub origin: String,
    pub state: Arc<ZauthState>,
}

impl StubZauth {
    pub async fn start() -> Self {
        let state = Arc::new(ZauthState::default());
        state
            .keys
            .lock()
            .unwrap()
            .push((KID.to_string(), ZAUTH_SEED));
        let app = Router::new()
            .route("/.well-known/jwks.json", get(jwks))
            .route("/v1/auth/introspect", post(introspect))
            .with_state(Arc::clone(&state));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { origin, state }
    }

    pub fn identity(&self) -> ZauthIdentity {
        identity_at(&self.origin)
    }
}

async fn jwks(State(state): State<Arc<ZauthState>>) -> Json<Value> {
    state.key_fetches.fetch_add(1, Ordering::SeqCst);
    let keys: Vec<Value> = state
        .keys
        .lock()
        .unwrap()
        .iter()
        .map(|(kid, seed)| {
            let x = SigningKey::from_bytes(&[*seed; 32]).verifying_key();
            json!({ "kty": "OKP", "crv": "Ed25519", "alg": "EdDSA", "use": "sig",
                    "kid": kid, "x": URL_SAFE_NO_PAD.encode(x.to_bytes()) })
        })
        .collect();
    Json(json!({ "keys": keys }))
}

/// As zauth: the bearer must be the token asked about.
async fn introspect(
    State(state): State<Arc<ZauthState>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    state.introspections.fetch_add(1, Ordering::SeqCst);
    if state.broken.load(Ordering::SeqCst) {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({})));
    }
    let token = body["token"].as_str().unwrap_or_default();
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());
    if token.is_empty() || bearer != Some(format!("Bearer {token}").as_str()) {
        let error = json!({ "error": { "code": "UNAUTHORIZED" } });
        return (StatusCode::UNAUTHORIZED, Json(error));
    }
    let payload = token.split('.').nth(1).unwrap_or_default();
    let claims: Value = URL_SAFE_NO_PAD
        .decode(payload)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let sub = claims["sub"].as_str().unwrap_or_default().to_string();
    let active = !state.signed_out.lock().unwrap().contains(&sub);
    (
        StatusCode::OK,
        Json(json!({ "active": active, "identity_id": sub, "capabilities": [] })),
    )
}

pub fn identity_at(origin: &str) -> ZauthIdentity {
    ZauthIdentity::new(&ZauthConfig {
        url: origin.to_string(),
        issuer: DEFAULT_ZAUTH_ISSUER.to_string(),
        audience: DEFAULT_ZAUTH_AUDIENCE.to_string(),
        timeout: Duration::from_secs(5),
        jwks_cache: Duration::from_secs(600),
    })
    .unwrap()
}

#[test]
fn fixed_tokens_are_signed_by_the_stub_key() {
    assert_eq!(sign_raw(ZAUTH_SEED, GOOD_HEADER, GOOD_CLAIMS), GOOD_TOKEN);
    let other = GOOD_CLAIMS.replace(USER, OTHER_USER);
    assert_eq!(sign_raw(ZAUTH_SEED, GOOD_HEADER, &other), OTHER_TOKEN);
}

/// An in-memory [`Accounts`]: tenants by zOS id, and a switch to make the
/// database "down".
#[derive(Default)]
pub struct FakeAccounts {
    pub tenants: Mutex<HashMap<String, Tenant>>,
    pub down: bool,
    /// The database answers, but a sign-in's queries fail (no schema).
    pub no_schema: bool,
    /// What the database role says about row-level security.
    pub bypasses_rls: Option<bool>,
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

    async fn check_sign_in(&self) -> Result<(), DbError> {
        if self.no_schema {
            return Err(DbError::Query {
                what: "find the user",
                target: "the test database".to_string(),
                why: "relation \"users\" does not exist".to_string(),
            });
        }
        self.fail()
    }

    async fn bypasses_rls(&self) -> Result<Option<bool>, DbError> {
        self.fail()?;
        Ok(self.bypasses_rls)
    }
}

/// The app over `identity` and `accounts`, trusting a sign-in for a minute.
pub fn app(identity: ZauthIdentity, accounts: Arc<FakeAccounts>) -> Router {
    app_with_uploads(identity, accounts, None)
}

/// [`app`], keeping uploads in `uploads`, as the server does.
pub fn app_with_uploads(
    identity: ZauthIdentity,
    accounts: Arc<FakeAccounts>,
    uploads: Option<Arc<BlobStore>>,
) -> Router {
    app_on(identity, accounts, uploads, aura_api::uploads::FILE_LIMIT)
}

/// [`app_with_uploads`], taking files up to `file_limit`.
pub fn app_on(
    identity: ZauthIdentity,
    accounts: Arc<FakeAccounts>,
    uploads: Option<Arc<BlobStore>>,
    file_limit: usize,
) -> Router {
    let hubs = HubParts {
        grants: Arc::default(),
        signs: true,
        origin: None,
        cloud: None,
        github: None,
    };
    app_with_hubs(identity, accounts, uploads, file_limit, &hubs)
}

/// The origin the test app's hub tokens name.
pub const HUB_ORIGIN: &str = "https://api.aura.test";
/// The seed of the test app's hub-token key.
pub const HUB_SIGNING_SEED: [u8; 32] = [42; 32];

/// The hub-token parts of a test app: its grants, kept for the test to
/// look at, and whether it has a hub-token key.
pub struct HubParts {
    pub grants: Arc<MemoryHubGrants>,
    pub signs: bool,
    /// The origin hub tokens name; [`HUB_ORIGIN`] when `None`.
    pub origin: Option<String>,
    /// Cloud hubs over a fake boxd, when the test makes them.
    pub cloud: Option<Arc<aura_api::cloud_hubs::CloudHubs>>,
    /// The GitHub App over a fake GitHub, when the test has one.
    pub github: Option<Arc<aura_api::github::GithubService>>,
}

/// [`app_on`] with `hubs`' grants and key.
pub fn app_with_hubs(
    identity: ZauthIdentity,
    accounts: Arc<FakeAccounts>,
    uploads: Option<Arc<BlobStore>>,
    file_limit: usize,
    hubs: &HubParts,
) -> Router {
    app_with_runner(identity, accounts, uploads, file_limit, hubs, None)
}

pub fn app_with_runner(
    identity: ZauthIdentity,
    accounts: Arc<FakeAccounts>,
    uploads: Option<Arc<BlobStore>>,
    file_limit: usize,
    hubs: &HubParts,
    runner: Option<Arc<aura_api::runner::Relay>>,
) -> Router {
    app_with_pool(identity, accounts, uploads, file_limit, hubs, runner, None)
}

pub fn app_with_pool(
    identity: ZauthIdentity,
    accounts: Arc<dyn Accounts>,
    uploads: Option<Arc<BlobStore>>,
    file_limit: usize,
    hubs: &HubParts,
    runner: Option<Arc<aura_api::runner::Relay>>,
    runner_pool: Option<aura_db::PgPool>,
) -> Router {
    let state = test_state(
        Box::new(identity),
        accounts,
        uploads,
        file_limit,
        hubs,
        runner,
        runner_pool,
    );
    test_router(state)
}

pub fn test_state(
    identity: Box<dyn aura_api::auth::Identity>,
    accounts: Arc<dyn Accounts>,
    uploads: Option<Arc<BlobStore>>,
    file_limit: usize,
    hubs: &HubParts,
    runner: Option<Arc<aura_api::runner::Relay>>,
    runner_pool: Option<aura_db::PgPool>,
) -> AppState {
    let signer = hubs.signs.then(|| HubSigner::from_seed(&HUB_SIGNING_SEED));
    AppState {
        authenticator: Arc::new(Authenticator::new(identity, Duration::from_secs(60))),
        accounts,
        devices: Arc::new(MemoryDevices::default()),
        hubs: Arc::new(aura_api::hubs::MemoryHubs::default()),
        grants: hubs.grants.clone(),
        records: Arc::new(aura_api::hub_records::MemoryHubRecords::default()),
        hub_auth: Arc::new(HubAuth::new(
            signer,
            hubs.origin.as_deref().unwrap_or(HUB_ORIGIN),
        )),
        notes: Arc::new(MemoryNotes::default()),
        uploads,
        file_limit,
        cloud_hubs: hubs.cloud.clone(),
        runner_pool,
        runner,
        github_links: Arc::new(aura_api::github::MemoryGithubLinks::default()),
        github: hubs.github.clone(),
    }
}

pub fn test_router(state: AppState) -> Router {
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
