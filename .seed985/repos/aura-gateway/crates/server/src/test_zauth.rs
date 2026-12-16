//! zauth for the server's tests: a test Ed25519 key, a loopback server
//! publishing it as zauth's key set, and zauth access tokens signed with
//! it. Tests sign in the way users do, with no gateway secret.

use std::time::{SystemTime, UNIX_EPOCH};

use aura_gateway_auth::{TokenValidator, ZauthConfig};
use axum::routing::get;
use axum::{Json, Router};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde_json::{json, Value};

/// The issuer and audience the test tokens carry.
pub(crate) const ISSUER: &str = "https://zid.example.test";
pub(crate) const AUDIENCE: &str = "zero-vault";

/// The key id of the test tokens.
const KID: &str = "server-test-key";

/// The Ed25519 key the stub publishes (PKCS#8 PEM) and its public `x`.
const PUBLISHED_PEM: &str = "-----BEGIN PRIVATE KEY-----\n\
    MC4CAQAwBQYDK2VwBCIEIFPIvg+l6qv7xL5vAhGMNd8cYa/aKfUMKlJV0TIvBdnw\n\
    -----END PRIVATE KEY-----\n";
const PUBLISHED_X: &str = "-maIr2ZsIsxiIVo5SqJqsSWMJLQOY9M-X5mlQuxmNeM";

/// A key nobody publishes, for tokens that must be refused.
const UNPUBLISHED_PEM: &str = "-----BEGIN PRIVATE KEY-----\n\
    MC4CAQAwBQYDK2VwBCIEIDYE7/pVU4nkvgg8XNQmExgxR+WKFX6fbyGch1G4TkY0\n\
    -----END PRIVATE KEY-----\n";

/// `claims` signed with the Ed25519 key `pem`, under [`KID`].
fn sign(pem: &str, claims: &Value) -> String {
    let mut header = Header::new(Algorithm::EdDSA);
    header.kid = Some(KID.to_string());
    let key = EncodingKey::from_ed_pem(pem.as_bytes()).expect("test key parses");
    encode(&header, claims, &key).expect("test token signs")
}

/// Start a zauth stub publishing the test key, returning its origin.
/// Synchronous so plain test helpers can call it; it must run inside a
/// Tokio runtime (every `#[tokio::test]`), which serves it until the
/// test ends.
pub(crate) fn start_stub() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("binds a loopback port");
    listener.set_nonblocking(true).expect("non-blocking");
    let origin = format!("http://{}", listener.local_addr().expect("has an address"));
    let listener = tokio::net::TcpListener::from_std(listener).expect("inside a Tokio runtime");
    let jwk = json!({
        "kty": "OKP", "crv": "Ed25519", "x": PUBLISHED_X, "kid": KID,
        "alg": "EdDSA", "use": "sig",
    });
    let app = Router::new().route(
        "/.well-known/jwks.json",
        get(move || {
            let jwk = jwk.clone();
            async move { Json(json!({ "keys": [jwk] })) }
        }),
    );
    tokio::spawn(async move { axum::serve(listener, app).await });
    origin
}

/// zauth as the test tokens describe it, at `origin`.
pub(crate) fn config(origin: &str) -> ZauthConfig {
    ZauthConfig {
        url: origin.to_string(),
        issuer: ISSUER.to_string(),
        audience: AUDIENCE.to_string(),
    }
}

/// A validator taking the test tokens from a fresh zauth stub. aura-api
/// tokens point at the stub too, so no test reaches the internet.
pub(crate) fn validator() -> TokenValidator {
    let origin = start_stub();
    TokenValidator::new()
        .with_aura_api_origin(&origin)
        .with_zauth(&config(&origin))
}

fn claims(user_id: &str) -> Value {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("after the epoch")
        .as_secs();
    json!({
        "iss": ISSUER,
        "aud": [AUDIENCE],
        "sub": user_id,
        "session_id": "0190a0a0-0000-7000-8000-00000000000b",
        "iat": now,
        "nbf": now,
        "exp": now + 900,
    })
}

/// A current zauth access token for `user_id`.
pub(crate) fn token(user_id: &str) -> String {
    sign(PUBLISHED_PEM, &claims(user_id))
}

/// A token like [`token`] but signed by a key zauth doesn't publish.
pub(crate) fn forged_token(user_id: &str) -> String {
    sign(UNPUBLISHED_PEM, &claims(user_id))
}
