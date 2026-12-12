//! [`GrpcBoxd`]: [`super::Boxd`] over boxd's public gRPC API
//! (`boxd.api.v1.BoxdApi`), the live client aura-api makes cloud hubs
//! with. It mirrors the harness's `aura-engine-cloud` boxd client
//! (aura-api depends on no harness crate; `build.rs` compiles the same
//! vendored `api.proto`).
//!
//! # Behaviour
//!
//! - Account and key calls (`ListOrgs`, `CreateApiKey`, ...) and the
//!   fleet calls (`CreateVm`, `ListVms`) go to the home endpoint
//!   (`BOXD_BASE_URL`). Calls about one machine go to its region's
//!   endpoint (`nyc.boxd.sh:9443` for `nyc`), remembered per machine.
//! - Every call carries `authorization: Bearer <jwt>` from the key's
//!   [`token::TokenSource`] and is bounded by [`CALL_TIMEOUT`],
//!   [`CREATE_TIMEOUT`] or the `Exec`'s own timeout. An `UNAUTHENTICATED`
//!   answer drops the cached token and retries once.
//! - The org is `BOXD_ORG`, else the central key's default org
//!   (`ListOrgs`), resolved on first use and kept.
//!
//! [`CALL_TIMEOUT`]: super::boxd::CALL_TIMEOUT
//! [`CREATE_TIMEOUT`]: super::boxd::CREATE_TIMEOUT

mod call;
mod calls;
mod exec;
mod proto;
mod token;
mod wire;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::OnceCell;
use tonic::transport::Channel;

use self::token::TokenSource;
use super::boxd::{BoxdError, CALL_TIMEOUT};
use crate::config::{CloudHubConfig, Secret};

/// Limit on connecting to an endpoint.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// boxd over gRPC, acting with one key.
pub struct GrpcBoxd {
    /// This client's key's tokens.
    tokens: Arc<TokenSource>,
    /// What every client made from one config shares.
    shared: Arc<Shared>,
}

/// The endpoint, the org and the connections, the same whichever key
/// acts ([`GrpcBoxd::with_key`]).
struct Shared {
    base_url: String,
    exchange_url: String,
    http: reqwest::Client,
    /// `BOXD_ORG`, if set.
    configured_org: Option<String>,
    /// The org in use, once known.
    org: OnceCell<String>,
    /// The central key's tokens, which resolve the org.
    org_tokens: Arc<TokenSource>,
    channels: Mutex<HashMap<String, Channel>>,
    /// Region endpoint of each machine seen, by name.
    endpoints: Mutex<HashMap<String, String>>,
}

impl std::fmt::Debug for GrpcBoxd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GrpcBoxd")
            .field("base_url", &self.shared.base_url)
            .field("org", &self.shared.configured_org)
            .finish_non_exhaustive()
    }
}

/// `mutex`'s value: a panic elsewhere leaves only caches behind it.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl GrpcBoxd {
    /// The client for `config`, acting with its `BOXD_API_KEY`.
    ///
    /// # Errors
    ///
    /// [`BoxdError::Failed`] when no HTTP client can be built for the key
    /// exchange.
    pub fn new(config: &CloudHubConfig) -> Result<Self, BoxdError> {
        let base_url = wire::normalize_url(&config.base_url);
        let exchange_url = wire::exchange_url_for(&base_url);
        let http = token::http_client()?;
        let tokens = Arc::new(TokenSource::new(
            config.boxd_api_key.clone(),
            exchange_url.clone(),
            http.clone(),
        ));
        let shared = Shared {
            base_url,
            exchange_url,
            http,
            configured_org: config.org.clone().filter(|org| !org.trim().is_empty()),
            org: OnceCell::new(),
            org_tokens: Arc::clone(&tokens),
            channels: Mutex::new(HashMap::new()),
            endpoints: Mutex::new(HashMap::new()),
        };
        Ok(Self {
            tokens,
            shared: Arc::new(shared),
        })
    }

    /// The same boxd, endpoint and org, acting as `key`.
    #[must_use]
    pub fn with_key(&self, key: &Secret) -> Self {
        let tokens = TokenSource::new(
            key.clone(),
            self.shared.exchange_url.clone(),
            self.shared.http.clone(),
        );
        Self {
            tokens: Arc::new(tokens),
            shared: Arc::clone(&self.shared),
        }
    }

    /// The org calls act in: `BOXD_ORG`, or the central key's default.
    async fn org(&self) -> Result<String, BoxdError> {
        let shared = &self.shared;
        shared
            .org
            .get_or_try_init(|| async {
                if let Some(org) = &shared.configured_org {
                    return Ok(org.clone());
                }
                let central = Self {
                    tokens: Arc::clone(&shared.org_tokens),
                    shared: Arc::clone(shared),
                };
                let answer = central
                    .unary(
                        "ListOrgs",
                        &shared.base_url,
                        proto::ListOrgsRequest {},
                        CALL_TIMEOUT,
                        |mut c, r| async move { c.list_orgs(r).await },
                    )
                    .await?;
                wire::pick_org(&answer).ok_or(BoxdError::Failed {
                    op: "ListOrgs",
                    why: "the key has no default org; set BOXD_ORG".into(),
                })
            })
            .await
            .cloned()
    }
}
