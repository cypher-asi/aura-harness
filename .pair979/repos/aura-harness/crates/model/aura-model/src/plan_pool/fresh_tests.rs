//! The pool's calls leave connections that may hold an old token.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;

use aura_core_auth::{AuthError, InferenceCredential};

use super::tests::{account, complete, credential, request, NOW};
use super::*;
use crate::MockProvider;

/// A provider behind a proxy that puts the token in: connections opened
/// before the token was renewed (`stale`) are refused until dropped.
#[derive(Default)]
struct Proxied {
    stale: AtomicBool,
    /// The provider refuses the token itself, whatever the connection.
    revoked: bool,
    drops: AtomicUsize,
    calls: Mutex<Vec<String>>,
}

impl Proxied {
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn drops(&self) -> usize {
        self.drops.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl ModelProvider for Proxied {
    fn name(&self) -> &'static str {
        "anthropic"
    }

    async fn complete(&self, request: ModelRequest) -> Result<ModelResponse, ReasonerError> {
        let token = request.auth_token.clone().unwrap_or_default();
        let id = token.trim_start_matches("token-").to_string();
        self.calls.lock().unwrap().push(id.clone());
        if self.revoked || self.stale.load(Ordering::SeqCst) {
            return Err(ReasonerError::Api {
                status: 401,
                message: "OAuth access token has been revoked".into(),
            });
        }
        MockProvider::simple_response(format!("from {id}"))
            .complete(request)
            .await
    }

    async fn health_check(&self) -> bool {
        true
    }

    fn drop_connections(&self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
        self.stale.store(false, Ordering::SeqCst);
    }
}

/// A resolver, on a cloud machine (`in_transit`) or the user's computer.
#[derive(Default)]
struct Routes {
    accounts: Vec<PlanAccount>,
    in_transit: bool,
    generation: AtomicU64,
}

#[async_trait]
impl CredentialResolver for Routes {
    async fn inference_credential(
        &self,
        provider: ProviderKind,
    ) -> Result<InferenceCredential, AuthError> {
        Ok(credential(provider, "only"))
    }

    async fn accounts(&self, _provider: ProviderKind) -> Vec<PlanAccount> {
        self.accounts.clone()
    }

    async fn account_credential(
        &self,
        provider: ProviderKind,
        account: &str,
    ) -> Result<InferenceCredential, AuthError> {
        Ok(credential(provider, account))
    }

    fn routes_generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    fn swapped_in_transit(&self) -> bool {
        self.in_transit
    }
}

fn pool(ids: &[&str], in_transit: bool, proxied: Proxied) -> (PlanPool, Arc<Proxied>, Arc<Routes>) {
    let proxied = Arc::new(proxied);
    let routes = Arc::new(Routes {
        accounts: ids.iter().map(|id| account(id)).collect(),
        in_transit,
        generation: AtomicU64::new(7),
    });
    let pool = PlanPool::new(
        ProviderKind::Claude,
        proxied.clone(),
        routes.clone(),
        Arc::new(PlanBook::in_memory()),
    )
    .with_clock(|| NOW);
    (pool, proxied, routes)
}

fn stale() -> Proxied {
    Proxied {
        stale: AtomicBool::new(true),
        ..Proxied::default()
    }
}

#[tokio::test]
async fn a_refusal_on_a_cloud_machine_is_tried_again_on_a_new_connection() {
    let (pool, proxied, _) = pool(&["a", "b"], true, stale());
    let (answer, notices) = complete(&pool, request(None)).await;
    assert_eq!(answer.unwrap(), "from a");
    assert_eq!(proxied.calls(), ["a", "a"], "the same account, once more");
    assert_eq!(proxied.drops(), 1);
    assert!(notices.is_empty(), "no account was left");
}

#[tokio::test]
async fn a_plan_with_one_credential_is_tried_again_too() {
    let (pool, proxied, _) = pool(&[], true, stale());
    let (answer, _) = complete(&pool, request(None)).await;
    assert_eq!(answer.unwrap(), "from only");
    assert_eq!(proxied.calls(), ["only", "only"]);
}

#[tokio::test]
async fn a_token_refused_on_a_new_connection_too_moves_to_the_next_account() {
    let revoked = Proxied {
        revoked: true,
        ..Proxied::default()
    };
    let (pool, proxied, _) = pool(&["a", "b"], true, revoked);
    let (answer, _) = complete(&pool, request(None)).await;
    assert!(matches!(
        answer,
        Err(ReasonerError::Api { status: 401, .. })
    ));
    assert_eq!(proxied.calls(), ["a", "a", "b", "b"], "one more try each");
}

#[tokio::test]
async fn the_users_computer_never_tries_a_refused_token_again() {
    let (pool, proxied, _) = pool(&["a"], false, stale());
    let (answer, _) = complete(&pool, request(None)).await;
    assert!(answer.is_err());
    assert_eq!(proxied.calls(), ["a"]);
    assert_eq!(proxied.drops(), 0);
}

#[tokio::test]
async fn renewed_routes_open_new_connections_before_the_next_call() {
    let (pool, proxied, routes) = pool(&["a"], true, Proxied::default());
    complete(&pool, request(None)).await.0.unwrap();
    assert_eq!(proxied.drops(), 0, "the routes it started with");

    // The token was renewed and the node sent its routes again.
    proxied.stale.store(true, Ordering::SeqCst);
    routes.generation.fetch_add(1, Ordering::SeqCst);
    let (answer, _) = complete(&pool, request(None)).await;
    assert_eq!(answer.unwrap(), "from a");
    assert_eq!(proxied.drops(), 1);
    assert_eq!(proxied.calls(), ["a", "a"], "served first time: no refusal");

    complete(&pool, request(None)).await.0.unwrap();
    assert_eq!(proxied.drops(), 1, "the same routes keep their connections");
}
