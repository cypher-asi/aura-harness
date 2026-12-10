//! A stub of zauth on `127.0.0.1:0`: real OPAQUE over zauth's suite,
//! sessions with rotating refresh tokens, and revocation. It also stands
//! in for the check aura-api makes of each bearer (`identity_of`).

use aura_auth_zid::ZauthOpaque;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use opaque_ke::{
    ClientRegistration, ClientRegistrationFinishParameters, CredentialFinalization,
    CredentialRequest, ServerLogin, ServerLoginParameters, ServerRegistration, ServerSetup,
};
use rand_core::OsRng;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

type Answer = (StatusCode, Json<Value>);

/// One session as the stub keeps it.
#[derive(Clone)]
pub struct Session {
    pub identity: String,
    pub access_token: String,
    pub refresh_token: String,
    pub revoked: bool,
}

#[derive(Default)]
struct Store {
    users: HashMap<String, (ServerRegistration<ZauthOpaque>, String)>,
    logins: HashMap<String, (ServerLogin<ZauthOpaque>, String)>,
    sessions: HashMap<String, Session>,
}

struct Inner {
    setup: ServerSetup<ZauthOpaque>,
    store: Mutex<Store>,
    next: AtomicU64,
    refreshes: AtomicU64,
}

/// The running stub.
#[derive(Clone)]
pub struct Zauth {
    pub origin: String,
    inner: Arc<Inner>,
}

impl Zauth {
    pub async fn start() -> Self {
        let inner = Arc::new(Inner {
            setup: ServerSetup::new(&mut OsRng),
            store: Mutex::default(),
            next: AtomicU64::new(1),
            refreshes: AtomicU64::new(0),
        });
        let app = Router::new()
            .route("/v1/auth/login/email/init", post(init))
            .route("/v1/auth/login/email/finish", post(finish))
            .route("/v1/auth/refresh", post(refresh))
            .route("/v1/session/revoke", post(revoke))
            .with_state(Arc::clone(&inner));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { origin, inner }
    }

    /// Register `email` with `password`; the identity id.
    pub fn register(&self, email: &str, password: &str) -> String {
        let client =
            ClientRegistration::<ZauthOpaque>::start(&mut OsRng, password.as_bytes()).unwrap();
        let server =
            ServerRegistration::start(&self.inner.setup, client.message, email.as_bytes()).unwrap();
        let upload = client
            .state
            .finish(
                &mut OsRng,
                password.as_bytes(),
                server.message,
                ClientRegistrationFinishParameters::default(),
            )
            .unwrap();
        let identity = format!(
            "identity-{}",
            self.inner.next.fetch_add(1, Ordering::SeqCst)
        );
        self.inner.store.lock().unwrap().users.insert(
            email.to_string(),
            (ServerRegistration::finish(upload.message), identity.clone()),
        );
        identity
    }

    pub fn session(&self, id: &str) -> Session {
        self.inner.store.lock().unwrap().sessions[id].clone()
    }

    pub fn refreshes(&self) -> u64 {
        self.inner.refreshes.load(Ordering::SeqCst)
    }

    /// The identity whose live access token `token` is: what aura-api
    /// reads after checking a token's signature and expiry.
    pub fn identity_of(&self, token: &str) -> Option<String> {
        let store = self.inner.store.lock().unwrap();
        store
            .sessions
            .values()
            .find(|s| !s.revoked && s.access_token == token)
            .map(|s| s.identity.clone())
    }

    /// Stop accepting session `id`'s access token, as when it expired
    /// earlier than the phone's clock says; its refresh token still works.
    pub fn expire_access(&self, id: &str) {
        let mut store = self.inner.store.lock().unwrap();
        if let Some(session) = store.sessions.get_mut(id) {
            session.access_token = "expired".to_string();
        }
    }

    /// End session `id`, as signing out elsewhere does.
    pub fn revoke(&self, id: &str) {
        let mut store = self.inner.store.lock().unwrap();
        if let Some(session) = store.sessions.get_mut(id) {
            session.revoked = true;
        }
    }
}

fn refused(status: StatusCode, code: &str) -> Answer {
    (
        status,
        Json(json!({ "error": { "code": code, "message": code } })),
    )
}

fn token(inner: &Inner, identity: &str) -> String {
    let n = inner.next.fetch_add(1, Ordering::SeqCst);
    let exp = chrono::Utc::now().timestamp() + 900;
    let payload = json!({ "sub": identity, "exp": exp, "n": n }).to_string();
    format!(
        "{}.{}.sig",
        URL_SAFE_NO_PAD.encode(br#"{"alg":"EdDSA","kid":"stub"}"#),
        URL_SAFE_NO_PAD.encode(payload)
    )
}

fn field<'a>(body: &'a Value, name: &str) -> &'a str {
    body[name].as_str().unwrap_or_default()
}

async fn init(State(inner): State<Arc<Inner>>, Json(body): Json<Value>) -> Answer {
    let email = field(&body, "email").to_string();
    let Ok(bytes) = STANDARD.decode(field(&body, "credential_request")) else {
        return refused(StatusCode::BAD_REQUEST, "INVALID_REQUEST");
    };
    let request = CredentialRequest::<ZauthOpaque>::deserialize(&bytes).unwrap();
    let mut store = inner.store.lock().unwrap();
    let file = store.users.get(&email).map(|(file, _)| file.clone());
    let started = ServerLogin::start(
        &mut OsRng,
        &inner.setup,
        file,
        request,
        email.as_bytes(),
        ServerLoginParameters::default(),
    )
    .unwrap();
    let id = format!("login-{}", inner.next.fetch_add(1, Ordering::SeqCst));
    store.logins.insert(id.clone(), (started.state, email));
    let response = serde_json::to_vec(&started.message).unwrap();
    (
        StatusCode::OK,
        Json(json!({ "login_state_id": id, "credential_response": STANDARD.encode(response) })),
    )
}

async fn finish(State(inner): State<Arc<Inner>>, Json(body): Json<Value>) -> Answer {
    let mut store = inner.store.lock().unwrap();
    let Some((state, email)) = store.logins.remove(field(&body, "login_state_id")) else {
        return refused(StatusCode::UNAUTHORIZED, "UNAUTHORIZED");
    };
    let bytes = STANDARD
        .decode(field(&body, "credential_finalization"))
        .unwrap();
    let message = CredentialFinalization::<ZauthOpaque>::deserialize(&bytes).unwrap();
    let identity = store.users.get(&email).map(|(_, id)| id.clone());
    let (Some(identity), Ok(_)) = (
        identity,
        state.finish(message, ServerLoginParameters::default()),
    ) else {
        return refused(StatusCode::UNAUTHORIZED, "UNAUTHORIZED");
    };
    let session_id = format!("session-{}", inner.next.fetch_add(1, Ordering::SeqCst));
    let session = Session {
        access_token: token(&inner, &identity),
        refresh_token: format!("rt-{}", inner.next.fetch_add(1, Ordering::SeqCst)),
        identity,
        revoked: false,
    };
    store.sessions.insert(session_id.clone(), session.clone());
    (
        StatusCode::OK,
        Json(json!({
            "access_token": session.access_token,
            "refresh_token": session.refresh_token,
            "session_id": session_id,
            "machine_id": "machine-login",
            "expires_at": "2099-01-01T00:00:00Z",
        })),
    )
}

async fn refresh(State(inner): State<Arc<Inner>>, Json(body): Json<Value>) -> Answer {
    inner.refreshes.fetch_add(1, Ordering::SeqCst);
    let mut store = inner.store.lock().unwrap();
    let Some(session) = store.sessions.get_mut(field(&body, "session_id")) else {
        return refused(StatusCode::NOT_FOUND, "NOT_FOUND");
    };
    if session.revoked || session.refresh_token != field(&body, "refresh_token") {
        // A spent refresh token ends the whole session, as zauth does.
        session.revoked = true;
        return refused(StatusCode::UNAUTHORIZED, "REFRESH_TOKEN_REUSE");
    }
    session.access_token = token(&inner, &session.identity);
    session.refresh_token = format!("rt-{}", inner.next.fetch_add(1, Ordering::SeqCst));
    (
        StatusCode::OK,
        Json(json!({
            "access_token": session.access_token,
            "refresh_token": session.refresh_token,
            "expires_at": "2099-01-01T00:00:00Z",
        })),
    )
}

async fn revoke(
    State(inner): State<Arc<Inner>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> StatusCode {
    let bearer = headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or_default()
        .to_string();
    let mut store = inner.store.lock().unwrap();
    match store.sessions.get_mut(field(&body, "session_id")) {
        Some(session) if !session.revoked && session.access_token == bearer => {
            session.revoked = true;
            StatusCode::NO_CONTENT
        }
        _ => StatusCode::UNAUTHORIZED,
    }
}
