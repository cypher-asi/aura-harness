//! [`GrpcBoxd`]: [`super::Boxd`] over boxd's public gRPC API
//! (`boxd.api.v1.BoxdApi`), the live client aura-api makes cloud hubs
//! with. It mirrors the harness's `aura-engine-cloud` boxd client
//! (aura-api depends on no harness crate; `build.rs` compiles the same
//! vendored `api.proto`).
//!
//! # Behaviour
//!
//! - Account calls (`ListOrgs`) and the fleet calls (`CreateVm`, `ListVms`) go to the home endpoint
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

mod allocation;
mod billing;
mod call;
mod calls;
mod exec;
mod instance;
mod plan;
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
use crate::config::CloudHubConfig;

/// Limit on connecting to an endpoint.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// boxd over gRPC, acting with one key.
pub struct GrpcBoxd {
    /// The key's tokens.
    tokens: Arc<TokenSource>,
    /// The endpoint, the org and the connections.
    shared: Arc<Shared>,
}

/// The endpoint, the org and the connections.
struct Shared {
    base_url: String,
    /// `BOXD_ORG`, if set.
    configured_org: Option<String>,
    /// The org in use, once known.
    org: OnceCell<String>,
    channels: Mutex<HashMap<String, Channel>>,
    /// Region endpoint by machine name and immutable allocation ID.
    endpoints: Mutex<HashMap<String, String>>,
    /// Unclaimed restores eligible for a single plan attachment, by ID.
    fresh: Mutex<HashMap<String, std::time::Instant>>,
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
            exchange_url,
            http,
        ));
        let shared = Shared {
            base_url,
            configured_org: config.org.clone().filter(|org| !org.trim().is_empty()),
            org: OnceCell::new(),
            channels: Mutex::new(HashMap::new()),
            endpoints: Mutex::new(HashMap::new()),
            fresh: Mutex::new(HashMap::new()),
        };
        Ok(Self {
            tokens,
            shared: Arc::new(shared),
        })
    }

    /// The org calls act in: `BOXD_ORG`, or the key's default.
    async fn org(&self) -> Result<String, BoxdError> {
        let shared = &self.shared;
        shared
            .org
            .get_or_try_init(|| async {
                if let Some(org) = &shared.configured_org {
                    return Ok(org.clone());
                }
                let answer = self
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
