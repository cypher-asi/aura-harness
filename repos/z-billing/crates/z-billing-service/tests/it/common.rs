//! The test harness: the real router on a `MemoryStore`, with users signed
//! in through real HS256 tokens (the zOS self-signed path), so the tests
//! exercise the production auth code. There is no test bypass.

use std::sync::Arc;

use axum::Router;
use axum_test::TestServer;
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};

use z_billing_core::UserId;
use z_billing_service::auth::{JwtClaims, SELF_SIGNED_KID};
use z_billing_service::{create_router, AppState, ServiceConfig};
use z_billing_store::{MemoryStore, Store};

/// The `AUTH_COOKIE_SECRET` the harness signs user tokens with.
pub const TEST_COOKIE_SECRET: &str = "test-cookie-secret";

/// The service and admin keys the harness configures.
pub const TEST_SERVICE_KEY: &str = "test-service-key";
pub const TEST_ADMIN_KEY: &str = "test-admin-key";

/// Test harness containing everything needed for integration tests.
pub struct TestHarness {
    /// The test server for making HTTP requests.
    pub server: TestServer,
    /// The backing store for direct setup and assertions.
    pub store: Arc<MemoryStore>,
    /// The app state the server runs on.
    pub state: AppState,
    /// A test user ID for authenticated requests.
    pub test_user_id: UserId,
    /// The service API key for service-to-service requests.
    pub service_api_key: String,
    /// The admin API key for admin-only requests.
    pub admin_api_key: String,
}

/// The configuration the harness runs with.
pub fn test_config() -> ServiceConfig {
    ServiceConfig {
        listen_addr: "127.0.0.1:0".into(),
        auth_base_url: "http://localhost".into(),
        auth_cookie_secret: Some(TEST_COOKIE_SECRET.into()),
        service_api_key: Some(TEST_SERVICE_KEY.into()),
        admin_api_key: Some(TEST_ADMIN_KEY.into()),
        ..ServiceConfig::default()
    }
}

/// A zOS-style HS256 token for `user_id`, signed with `secret`.
pub fn sign_token(user_id: &UserId, secret: &str) -> String {
    let mut header = Header::new(Algorithm::HS256);
    header.kid = Some(SELF_SIGNED_KID.to_string());
    let claims = JwtClaims {
        id: Some(user_id.to_string()),
        exp: Some(chrono::Utc::now().timestamp() + 3600),
        ..JwtClaims::default()
    };
    encode(
        &header,
        &claims,
        &EncodingKey::from_secret(secret.as_bytes()),
    )
    .unwrap()
}

/// `Authorization` header value for `user_id`.
pub fn bearer(user_id: &UserId) -> String {
    format!("Bearer {}", sign_token(user_id, TEST_COOKIE_SECRET))
}

impl TestHarness {
    /// Create a new test harness with a fresh store.
    #[must_use]
    pub fn new() -> Self {
        Self::with_config(test_config())
    }

    /// Create a harness running with `config`.
    #[must_use]
    pub fn with_config(config: ServiceConfig) -> Self {
        let store = Arc::new(MemoryStore::new());
        let service_api_key = config.service_api_key.clone().unwrap_or_default();
        let admin_api_key = config.admin_api_key.clone().unwrap_or_default();
        let state = AppState::new(store.clone(), config);
        let router: Router = create_router(state.clone());
        let server = TestServer::new(router).unwrap();
        Self {
            server,
            store,
            state,
            test_user_id: UserId::generate(),
            service_api_key,
            admin_api_key,
        }
    }

    /// Get the authorization header for user authentication.
    #[must_use]
    pub fn user_auth_header(&self) -> String {
        bearer(&self.test_user_id)
    }

    /// Get the admin API key header value.
    #[must_use]
    pub fn admin_key_header(&self) -> String {
        self.admin_api_key.clone()
    }

    /// Serve the same app (same store) over real HTTP on a free local
    /// port, for tests that need requests truly in parallel. Returns its
    /// base URL; the server lives as long as the test's runtime.
    pub async fn serve_http(&self) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = create_router(self.state.clone());
        tokio::spawn(async move { axum::serve(listener, router).await });
        format!("http://{addr}")
    }

    /// Whether the store has no account for `user_id`.
    pub async fn store_has_no_account(&self, user_id: &UserId) -> bool {
        self.store.get_account(user_id).await.unwrap().is_none()
    }

    /// `user_id`'s account in the store.
    pub async fn store_account(&self, user_id: &UserId) -> z_billing_core::Account {
        self.store.get_account(user_id).await.unwrap().unwrap()
    }

    /// `user_id`'s balance in the store.
    pub async fn balance(&self, user_id: &UserId) -> i64 {
        self.store
            .get_account(user_id)
            .await
            .unwrap()
            .unwrap()
            .balance_cents
    }
}

impl Default for TestHarness {
    fn default() -> Self {
        Self::new()
    }
}
