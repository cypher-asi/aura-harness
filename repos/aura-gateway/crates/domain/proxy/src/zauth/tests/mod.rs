//! The gateway's zauth sign-in and the zpay calls that use it, against a
//! stub zauth and a stub zpay on one loopback server.

mod cache;
mod signing;
mod zpay_answers;

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicI64, AtomicU16, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine;
use serde_json::{json, Value};
use tokio::net::TcpListener;
use uuid::Uuid;

use super::session::{now_secs, token_claims};
use super::*;
use crate::billing::{self, Zpay};
use aura_gateway_core::AppError;

const MACHINE_ID: &str = "0b6c2a7e-3f4d-4b8a-9c1e-2d3f4a5b6c7d";
const IDENTITY_ID: &str = "6e1f6a3c-6f5e-4c43-9a59-6d7d9f1f2a10";
const SESSION_ID: &str = "5a0c3b8e-1d2f-4e6a-8b7c-9d0e1f2a3b4c";

fn machine_id() -> Uuid {
    Uuid::parse_str(MACHINE_ID).unwrap()
}

fn identity_id() -> Uuid {
    Uuid::parse_str(IDENTITY_ID).unwrap()
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// A base64 zid challenge for `machine`, as zauth's challenge endpoint
/// answers it.
fn challenge_for(machine: Uuid) -> String {
    let json = json!({
        "challenge_id": Uuid::new_v4(),
        "entity_id": machine,
        "entity_type": "Machine",
        "purpose": "authentication",
        "aud": "cypher",
        "iat": 1_797_000_000u64,
        "exp": 1_797_000_060u64,
        "nonce": (0..32).collect::<Vec<u8>>(),
        "used": false,
    });
    b64(&serde_json::to_vec(&json).unwrap())
}

/// What the stub zauth and zpay do and saw.
#[derive(Default)]
struct Stub {
    challenges: AtomicUsize,
    logins: AtomicUsize,
    refreshes: AtomicUsize,
    issued: AtomicUsize,
    /// Lifetime of issued tokens in seconds (0 means 900).
    token_lifetime: AtomicI64,
    /// Status of the sign-in and refresh endpoints (0 means 200).
    login_status: AtomicU16,
    refresh_status: AtomicU16,
    /// Audience stamped into issued tokens (None means `["zpay"]`).
    token_aud: Mutex<Option<Value>>,
    login_bodies: Mutex<Vec<Value>>,
    refresh_bodies: Mutex<Vec<Value>>,
    /// Statuses zpay answers, in order; 200 once empty.
    zpay_statuses: Mutex<VecDeque<u16>>,
    zpay_calls: Mutex<Vec<ZpayCall>>,
}

/// Everything zpay may receive besides the bearer token: no shared key,
/// service name or cookie.
const PLAIN_HEADERS: &[&str] = &[
    "authorization",
    "host",
    "accept",
    "accept-encoding",
    "content-type",
    "content-length",
    "user-agent",
];

#[derive(Clone, Debug)]
struct ZpayCall {
    path: String,
    authorization: Option<String>,
    other_headers: Vec<String>,
    body: Value,
}

impl Stub {
    /// A new unsigned JWT for zpay's audience and its refresh token.
    fn issue_token(&self) -> (String, String) {
        let n = self.issued.fetch_add(1, Ordering::SeqCst) + 1;
        let lifetime = match self.token_lifetime.load(Ordering::SeqCst) {
            0 => 900,
            s => s,
        };
        let aud = self
            .token_aud
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| json!(["zpay"]));
        let claims = json!({
            "sub": IDENTITY_ID,
            "aud": aud,
            "exp": now_secs() + lifetime,
            "jti": format!("token-{n}"),
        });
        let enc = |v: &Value| {
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(serde_json::to_vec(v).unwrap())
        };
        let header = enc(&json!({"alg": "EdDSA", "typ": "JWT"}));
        (
            format!("{header}.{}.sig", enc(&claims)),
            format!("refresh-{n}"),
        )
    }

    fn calls(&self) -> Vec<ZpayCall> {
        self.zpay_calls.lock().unwrap().clone()
    }

    fn status(code: &AtomicU16) -> StatusCode {
        match code.load(Ordering::SeqCst) {
            0 => StatusCode::OK,
            c => StatusCode::from_u16(c).unwrap(),
        }
    }
}

type Shared = Arc<Stub>;

async fn challenge(
    State(stub): State<Shared>,
    Query(query): Query<HashMap<String, String>>,
) -> Json<Value> {
    stub.challenges.fetch_add(1, Ordering::SeqCst);
    let machine = Uuid::parse_str(query.get("machine_id").unwrap()).unwrap();
    Json(json!({
        "challenge_id": Uuid::new_v4(),
        "challenge": challenge_for(machine),
        "expires_at": "2027-01-01T00:00:00Z",
    }))
}

async fn login(State(stub): State<Shared>, Json(body): Json<Value>) -> Response {
    stub.logins.fetch_add(1, Ordering::SeqCst);
    stub.login_bodies.lock().unwrap().push(body);
    let status = Stub::status(&stub.login_status);
    if status != StatusCode::OK {
        return (status, "zauth says no").into_response();
    }
    let (access_token, refresh_token) = stub.issue_token();
    Json(json!({
        "access_token": access_token,
        "refresh_token": refresh_token,
        "session_id": SESSION_ID,
        "machine_id": MACHINE_ID,
        "expires_at": "2027-01-01T00:00:00Z",
    }))
    .into_response()
}

async fn refresh(State(stub): State<Shared>, Json(body): Json<Value>) -> Response {
    stub.refreshes.fetch_add(1, Ordering::SeqCst);
    stub.refresh_bodies.lock().unwrap().push(body);
    let status = Stub::status(&stub.refresh_status);
    if status != StatusCode::OK {
        return (status, "refresh refused").into_response();
    }
    let (access_token, refresh_token) = stub.issue_token();
    Json(json!({
        "access_token": access_token,
        "refresh_token": refresh_token,
        "expires_at": "2027-01-01T00:00:00Z",
    }))
    .into_response()
}

fn record_zpay(stub: &Stub, path: &str, headers: &HeaderMap, body: Value) -> StatusCode {
    let authorization = headers
        .get("authorization")
        .map(|v| v.to_str().unwrap_or_default().to_string());
    stub.zpay_calls.lock().unwrap().push(ZpayCall {
        path: path.to_string(),
        authorization,
        other_headers: headers
            .keys()
            .map(|name| name.as_str().to_string())
            .filter(|name| !PLAIN_HEADERS.contains(&name.as_str()))
            .collect(),
        body,
    });
    let status = stub
        .zpay_statuses
        .lock()
        .unwrap()
        .pop_front()
        .unwrap_or(200);
    StatusCode::from_u16(status).unwrap()
}

async fn usage_check(
    State(stub): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    match record_zpay(&stub, "/v1/usage/check", &headers, body) {
        StatusCode::OK => {
            Json(json!({ "sufficient": true, "balance_cents": 1000, "required_cents": 3 }))
                .into_response()
        }
        status => (status, "zpay refused").into_response(),
    }
}

async fn usage(
    State(stub): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    match record_zpay(&stub, "/v1/usage", &headers, body) {
        StatusCode::OK => Json(json!({
            "success": true, "balance_cents": 997, "cost_cents": 3, "transaction_id": "txn_test",
        }))
        .into_response(),
        status => (status, "zpay refused").into_response(),
    }
}

/// A stub zauth and zpay and a [`Zpay`] signing in to that zauth.
struct Harness {
    stub: Shared,
    url: String,
    token: ServiceToken,
    zpay: Zpay,
}

async fn harness() -> Harness {
    harness_with(Stub::default()).await
}

async fn harness_with(stub: Stub) -> Harness {
    let stub = Arc::new(stub);
    let app = Router::new()
        .route(CHALLENGE_PATH, get(challenge))
        .route(LOGIN_PATH, post(login))
        .route(REFRESH_PATH, post(refresh))
        .route("/v1/usage/check", post(usage_check))
        .route("/v1/usage", post(usage))
        .with_state(Arc::clone(&stub));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });

    let http = reqwest::Client::new();
    let token = ServiceToken::zauth(
        http.clone(),
        ZauthSignIn::new(format!("{url}/"), machine_id()),
        Arc::new(FakeSigner),
    );
    let zpay = Zpay::new(http, &url, token.clone());
    Harness {
        stub,
        url,
        token,
        zpay,
    }
}

/// Checks the challenge is for our machine and answers a fixed signature;
/// the real zid signature is covered in `signing`.
struct FakeSigner;

impl ChallengeSigner for FakeSigner {
    fn sign_challenge(&self, challenge_b64: &str) -> Result<String, ZauthError> {
        let challenge = Challenge::from_base64(challenge_b64)?;
        assert_eq!(challenge.entity_id, machine_id());
        Ok("ab".repeat(8))
    }
}

impl Harness {
    async fn check(&self) -> Result<billing::CheckBalanceResponse, AppError> {
        billing::check_credits(
            &self.zpay,
            "user-1",
            0,
            Some("anthropic"),
            Some("aura-claude-opus-5"),
        )
        .await
    }

    fn zpay_answers(&self, statuses: &[u16]) {
        let mut queue = self.stub.zpay_statuses.lock().unwrap();
        queue.extend(statuses.iter().copied());
    }

    fn logins(&self) -> usize {
        self.stub.logins.load(Ordering::SeqCst)
    }

    fn refreshes(&self) -> usize {
        self.stub.refreshes.load(Ordering::SeqCst)
    }
}

fn bearer(call: &ZpayCall) -> &str {
    call.authorization
        .as_deref()
        .and_then(|v| v.strip_prefix("Bearer "))
        .expect("Authorization: Bearer <token>")
}

fn assert_billing_unavailable(error: AppError) {
    assert!(matches!(error, AppError::BillingError(_)), "{error:?}");
    let response = error.into_response();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}
