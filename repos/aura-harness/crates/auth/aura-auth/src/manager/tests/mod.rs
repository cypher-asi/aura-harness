use super::*;

use crate::vault::Vault;

use async_trait::async_trait;

use aura_core_auth::{
    AuthError as ProviderError, AuthorizationRequest, CredentialResolver, IdentityProvider,
    InferenceCredential, LinkGrant, LinkedAccount, OAuthTokens, Owner, ProviderKind,
    SubscriptionProvider,
};

use aura_core_auth::{CallbackParams, DeviceLogin, LoopbackRedirect, RedirectStrategy};

use chrono::Duration;

use chrono::Utc;

use std::sync::atomic::{AtomicUsize, Ordering};

use std::sync::{Arc, Mutex};

#[derive(Default)]
struct FakeSub {
    loopback: bool,
    device: bool,
    refreshes: AtomicUsize,
    expires_in: i64,
    /// How long before sign-in its tokens were issued.
    issued_ago: i64,
    refresh_outcome: Mutex<Option<ProviderError>>,
    refresh_pause: Option<(tokio::sync::Notify, tokio::sync::Notify)>,
    tier: Mutex<Option<String>>,
    /// Refresh tokens already spent: sent again, the refresh fails as a
    /// rotating provider's reuse detection does, revoking the grant.
    spent: Mutex<std::collections::HashSet<String>>,
    /// How many refreshes sent a spent refresh token
    reuses: AtomicUsize,
    /// The account (subject, email) the next code exchange signs in to,
    /// instead of `subject-1`.
    next_account: Mutex<Option<(String, String)>>,
    /// What [`SubscriptionProvider::token_works`] answers
    works: Mutex<Option<bool>>,
    /// How many times it was asked
    checks: AtomicUsize,
    /// Access tokens it refuses whatever `works` says; `*` refuses every one
    refuses: Mutex<std::collections::HashSet<String>>,
}

fn grant(access: &str, expires_in: i64, issued_ago: i64) -> LinkGrant {
    let now = Utc::now();
    LinkGrant {
        tokens: OAuthTokens {
            access_token: access.into(),
            refresh_token: Some(format!("refresh-for-{access}")),
            id_token: None,
            scope: "user:inference".into(),
            expires_at: now + Duration::seconds(expires_in),
            issued_at: Some(now - Duration::seconds(issued_ago)),
        },
        subject: Some("subject-1".into()),
        label: Some("me@example.com".into()),
        client_id: "issued".into(),
        plan_enabled: true,
    }
}

#[async_trait]
impl SubscriptionProvider for FakeSub {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Claude
    }

    fn redirect(&self) -> RedirectStrategy {
        RedirectStrategy {
            loopback: self.loopback.then_some(LoopbackRedirect {
                host: "127.0.0.1",
                path: "/callback",
                ports: &[],
            }),
            manual: Some("https://example.test/code"),
        }
    }

    fn uses_device_code(&self) -> bool {
        self.device
    }

    async fn start_device(&self, client_id: &str) -> Result<DeviceLogin, ProviderError> {
        Ok(DeviceLogin {
            verification_url: "https://example.test/device".into(),
            user_code: "ABCD-EFGH".into(),
            device_auth_id: "dev-1".into(),
            client_id: client_id.to_string(),
            interval_secs: 1,
        })
    }

    async fn complete_device(&self, login: &DeviceLogin) -> Result<LinkGrant, ProviderError> {
        assert_eq!(login.user_code, "ABCD-EFGH");
        Ok(grant("access-0", self.expires_in, self.issued_ago))
    }

    fn client_id(&self, previous: Option<&str>) -> String {
        previous.unwrap_or("dynamic").to_string()
    }

    fn authorization_url(&self, request: &AuthorizationRequest) -> Result<String, ProviderError> {
        Ok(format!(
            "https://example.test/authorize?state={}&redirect_uri={}",
            request.state, request.redirect_uri
        ))
    }

    async fn exchange(
        &self,
        _request: &AuthorizationRequest,
        callback: &CallbackParams,
    ) -> Result<LinkGrant, ProviderError> {
        match callback.code.as_deref() {
            Some("good") => {
                let mut grant = grant("access-0", self.expires_in, self.issued_ago);
                if let Some((subject, label)) = self.next_account.lock().unwrap().take() {
                    grant.tokens.access_token = format!("access-{label}");
                    grant.subject = Some(subject);
                    grant.label = Some(label);
                }
                Ok(grant)
            }
            _ => Err(ProviderError::Rejected {
                status: 400,
                code: "bad".into(),
                message: "bad code".into(),
            }),
        }
    }

    async fn refresh(
        &self,
        _account: &LinkedAccount,
        tokens: &OAuthTokens,
    ) -> Result<LinkGrant, ProviderError> {
        let n = self.refreshes.fetch_add(1, Ordering::SeqCst) + 1;
        let sent = tokens.refresh_token.clone().unwrap_or_default();
        if !self.spent.lock().unwrap().insert(sent) {
            self.reuses.fetch_add(1, Ordering::SeqCst);
            return Err(ProviderError::ReauthRequired(
                "invalid_grant: refresh token reused; the grant is revoked".into(),
            ));
        }
        if let Some((started, resume)) = &self.refresh_pause {
            started.notify_one();
            resume.notified().await;
        } else {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        if let Some(e) = self.refresh_outcome.lock().unwrap().take() {
            return Err(e);
        }
        Ok(grant(&format!("access-{n}"), 3600, 0))
    }

    async fn plan_tier(&self, _tokens: &OAuthTokens) -> Option<String> {
        self.tier.lock().unwrap().clone()
    }

    async fn token_works(&self, tokens: &OAuthTokens) -> Option<bool> {
        self.checks.fetch_add(1, Ordering::SeqCst);
        let refuses = self.refuses.lock().unwrap();
        if refuses.contains("*") || refuses.contains(&tokens.access_token) {
            return Some(false);
        }
        *self.works.lock().unwrap()
    }

    fn credential(&self, tokens: &OAuthTokens) -> InferenceCredential {
        InferenceCredential {
            provider: ProviderKind::Claude,
            bearer: tokens.access_token.clone(),
            headers: vec![],
            system_preamble: None,
        }
    }
}

fn manager(dir: &std::path::Path, sub: FakeSub) -> (AuthManager, Arc<FakeSub>) {
    let sub = Arc::new(sub);
    let manager = AuthManager::with_identity(Vault::files_at(dir), Arc::new(FakeZid::default()))
        .with_subscription(sub.clone());
    (manager, sub)
}

async fn link_by_paste(manager: &AuthManager) -> LinkedAccount {
    let pending = manager
        .begin_link(ProviderKind::Claude, LinkMode::Paste)
        .await
        .unwrap();
    assert!(pending.needs_paste());
    let state = url_state(pending.url());
    manager
        .finish_link(pending, Some(&format!("good#{state}")))
        .await
        .unwrap()
}

fn url_state(url: &str) -> String {
    url.split("state=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_string()
}

// ---- OpenRouter ----------------------------------------------------------

use aura_auth_openrouter::OpenRouterProvider;

/// Test-only key; the fixture accepts nothing else.
const OPENROUTER_KEY: &str = "sk-or-test-manager-key";

/// Bodies of `POST /api/v1/auth/keys` code exchanges the fixture saw.
type Exchanges = Arc<Mutex<Vec<serde_json::Value>>>;

/// Loopback OpenRouter fixture: exchanges any code for
/// [`OPENROUTER_KEY`] and describes that key on `GET /api/v1/key`.
async fn openrouter_fixture() -> (String, Exchanges) {
    use axum::http::{header::AUTHORIZATION, HeaderMap, StatusCode};
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use serde_json::{json, Value};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let exchanges = Exchanges::default();
    let log = exchanges.clone();
    let app = Router::new()
        .route(
            "/api/v1/auth/keys",
            post(move |Json(body): Json<Value>| {
                let log = log.clone();
                async move {
                    log.lock().unwrap().push(body);
                    Json(json!({"key": OPENROUTER_KEY, "user_id": "user-or"}))
                }
            }),
        )
        .route(
            "/api/v1/key",
            get(|headers: HeaderMap| async move {
                let bearer = headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok());
                if bearer != Some(format!("Bearer {OPENROUTER_KEY}").as_str()) {
                    return (StatusCode::UNAUTHORIZED, Json(json!({"error": "no"})));
                }
                (
                    StatusCode::OK,
                    Json(json!({"data": {"label": "Aura key", "limit_remaining": null}})),
                )
            }),
        );
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, exchanges)
}

fn openrouter_manager(dir: &std::path::Path, base: &str) -> AuthManager {
    AuthManager::with_identity(Vault::files_at(dir), Arc::new(FakeZid::default()))
        .with_subscription(Arc::new(OpenRouterProvider::fixture(base).unwrap()))
}

/// [`OpenRouterProvider`] that counts refresh calls.
struct CountingOpenRouter {
    inner: OpenRouterProvider,
    refreshes: AtomicUsize,
}

#[async_trait]
impl SubscriptionProvider for CountingOpenRouter {
    fn kind(&self) -> ProviderKind {
        self.inner.kind()
    }

    fn redirect(&self) -> RedirectStrategy {
        self.inner.redirect()
    }

    fn client_id(&self, previous: Option<&str>) -> String {
        self.inner.client_id(previous)
    }

    fn authorization_url(&self, request: &AuthorizationRequest) -> Result<String, ProviderError> {
        self.inner.authorization_url(request)
    }

    async fn exchange(
        &self,
        request: &AuthorizationRequest,
        callback: &CallbackParams,
    ) -> Result<LinkGrant, ProviderError> {
        self.inner.exchange(request, callback).await
    }

    async fn refresh(
        &self,
        account: &LinkedAccount,
        tokens: &OAuthTokens,
    ) -> Result<LinkGrant, ProviderError> {
        self.refreshes.fetch_add(1, Ordering::SeqCst);
        self.inner.refresh(account, tokens).await
    }

    async fn plan_tier(&self, tokens: &OAuthTokens) -> Option<String> {
        self.inner.plan_tier(tokens).await
    }

    fn credential(&self, tokens: &OAuthTokens) -> InferenceCredential {
        self.inner.credential(tokens)
    }

    async fn accept_api_key(&self, key: &str) -> Result<LinkGrant, ProviderError> {
        self.inner.accept_api_key(key).await
    }

    fn is_api_key(&self, pasted: &str) -> bool {
        self.inner.is_api_key(pasted)
    }
}

mod account_checks;
mod accounts;
mod keyring_timeout;
mod linking;
mod margins;
mod openrouter;
mod refresh;
mod refresh_across_processes;
mod refused;
mod zid;

use zid::FakeZid;

#[tokio::test]
async fn grok_existing_link_without_api_access_needs_consent_and_keeps_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let (m, sub) = manager(dir.path(), FakeSub::default());
    let m = m.with_subscription(Arc::new(aura_auth_grok::GrokProvider::new()));
    let mut old = grant("original", 3600, 0);
    old.tokens.scope = "openid profile grok-cli:access".into();
    let link = m
        .store_grant(sub.as_ref(), ProviderKind::Grok, &Owner::Local, old)
        .await
        .unwrap();
    let result = m
        .credential_when(&Owner::Local, ProviderKind::Grok, &link.id, 0, false)
        .await;
    assert!(matches!(result, Err(ProviderError::ReauthRequired(_))));
    assert!(!m.summary().can_use(ProviderKind::Grok));
    assert_eq!(m.vault.tokens(&link).unwrap().access_token, "original");
}

#[tokio::test]
async fn grok_no_userinfo_does_not_replace_existing_account() {
    let dir = tempfile::tempdir().unwrap();
    let (m, sub) = manager(dir.path(), FakeSub::default());
    let k = ProviderKind::Grok;
    let a = m
        .store_grant(sub.as_ref(), k, &Owner::Local, grant("first", 3600, 0))
        .await
        .unwrap();
    let mut next = grant("second", 3600, 0);
    next.subject = None;
    next.label = None;
    assert!(m
        .store_grant(sub.as_ref(), k, &Owner::Local, next)
        .await
        .is_err());
    assert!(
        m.vault.tokens(&a).unwrap().access_token == "first",
        "unidentified new login replaced the first credential"
    );
}
