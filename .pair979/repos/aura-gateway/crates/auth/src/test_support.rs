//! Test keys, a stub key set server and token minting.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde_json::{json, Value};

/// An Ed25519 test key: its id, PKCS#8 PEM and public `x`.
pub(crate) struct TestKey {
    pub(crate) kid: &'static str,
    pem: &'static str,
    x: &'static str,
}

pub(crate) const KEY_A: TestKey = TestKey {
    kid: "key-a",
    pem: "-----BEGIN PRIVATE KEY-----\n\
          MC4CAQAwBQYDK2VwBCIEIFPIvg+l6qv7xL5vAhGMNd8cYa/aKfUMKlJV0TIvBdnw\n\
          -----END PRIVATE KEY-----\n",
    x: "-maIr2ZsIsxiIVo5SqJqsSWMJLQOY9M-X5mlQuxmNeM",
};

pub(crate) const KEY_B: TestKey = TestKey {
    kid: "key-b",
    pem: "-----BEGIN PRIVATE KEY-----\n\
          MC4CAQAwBQYDK2VwBCIEIDYE7/pVU4nkvgg8XNQmExgxR+WKFX6fbyGch1G4TkY0\n\
          -----END PRIVATE KEY-----\n",
    x: "HIUQFMRIY4TVGi2i7bEZtcf-_8MALU8GbaYYdNa1WMo",
};

impl TestKey {
    fn jwk(&self) -> Value {
        json!({
            "kty": "OKP", "crv": "Ed25519", "x": self.x, "kid": self.kid,
            "alg": "EdDSA", "use": "sig",
        })
    }

    /// `claims` signed with this key, under key id `kid`.
    pub(crate) fn sign_as(&self, kid: &str, claims: &Value) -> String {
        let mut header = Header::new(Algorithm::EdDSA);
        header.kid = Some(kid.to_string());
        let key = EncodingKey::from_ed_pem(self.pem.as_bytes()).expect("test key parses");
        encode(&header, claims, &key).expect("test token signs")
    }

    /// `claims` signed with this key, under its own key id.
    pub(crate) fn sign(&self, claims: &Value) -> String {
        self.sign_as(self.kid, claims)
    }
}

#[derive(Clone, Default)]
struct StubState {
    keys: Arc<Mutex<Vec<Value>>>,
    fetches: Arc<AtomicUsize>,
}

/// aura-api's `/.well-known/jwks.json`, served on a loopback port.
pub(crate) struct JwksStub {
    pub(crate) origin: String,
    state: StubState,
}

impl JwksStub {
    /// A stub publishing `keys`.
    pub(crate) async fn serve(keys: &[&TestKey]) -> Self {
        let state = StubState::default();
        let app = Router::new()
            .route("/.well-known/jwks.json", get(jwks))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("binds a loopback port");
        let origin = format!("http://{}", listener.local_addr().expect("has an address"));
        tokio::spawn(async move { axum::serve(listener, app).await });
        let stub = Self { origin, state };
        stub.publish(keys);
        stub
    }

    /// Publish `keys` from now on.
    pub(crate) fn publish(&self, keys: &[&TestKey]) {
        *self.state.keys.lock().expect("not poisoned") = keys.iter().map(|k| k.jwk()).collect();
    }

    /// How many times the key set was fetched.
    pub(crate) fn fetches(&self) -> usize {
        self.state.fetches.load(Ordering::SeqCst)
    }
}

async fn jwks(State(state): State<StubState>) -> Json<Value> {
    state.fetches.fetch_add(1, Ordering::SeqCst);
    let keys = state.keys.lock().expect("not poisoned").clone();
    Json(json!({ "keys": keys }))
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs()
}

/// The claims aura-api puts in a gateway token issued by `origin` now.
pub(crate) fn gateway_claims(origin: &str) -> Value {
    let now = now();
    json!({
        "iss": origin,
        "aud": "aura-gateway",
        "sub": "user-1",
        "agent": "agent-1",
        "hub_id": "0190a0a0-0000-7000-8000-000000000001",
        "iat": now,
        "exp": now + 900,
        "jti": "jti-1",
    })
}

/// The issuer and audience the zauth tests' tokens carry.
pub(crate) const ZAUTH_TEST_ISSUER: &str = "https://zid.example.test";
pub(crate) const ZAUTH_TEST_AUDIENCE: &str = "zero-vault";

/// The claims of a zauth access token issued now, as zauth writes them
/// (`aud` a list).
pub(crate) fn zauth_claims() -> Value {
    let now = now();
    json!({
        "iss": ZAUTH_TEST_ISSUER,
        "aud": [ZAUTH_TEST_AUDIENCE],
        "sub": "0190a0a0-0000-7000-8000-00000000000a",
        "session_id": "0190a0a0-0000-7000-8000-00000000000b",
        "iat": now,
        "nbf": now,
        "exp": now + 900,
    })
}
