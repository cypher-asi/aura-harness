//! `/v1/cloud/launches` (`repos/aura-harness/docs/cloud-boot/`): the
//! `aura-launch` router, served for ZID callers and scoped owner cloud hubs over aura-api's boxd
//! client and the launch record in Postgres. Dark until a client asks its
//! capabilities; the old `/v1/cloud/vms` stays beside it, and both see
//! each other's `account_vms` rows.

mod caller;
mod node;
mod provider;

use super::agent_caller::AgentCaller;
use super::cloud_hub::CloudHubError;
use crate::error::ApiError;
use crate::hub_auth::HubAuthError;
use crate::state::AppState;
use async_trait::async_trait;
use aura_launch::env::{Clock, Entropy};
use aura_launch::phases::{Prerequisites, SCHEMA_NEEDED};
use aura_launch::record::{Release, Snapshot};
use aura_launch::routes::{Backend, Session};
use aura_launch::wire::messages::{self, Prerequisite};
use aura_launch::wire::LaunchFailure;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::Router;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// The launch routes, with their own state.
pub(super) fn router(state: AppState) -> Router {
    aura_launch::routes::router(Arc::new(ApiBackend { state }))
}

struct ApiBackend {
    state: AppState,
}

#[async_trait]
impl Backend for ApiBackend {
    async fn session(&self, parts: &mut Parts) -> Result<Session, LaunchFailure> {
        let agent = AgentCaller::from_request_parts(parts, &self.state)
            .await
            .map_err(|e| session_failure(&e))?;
        let hubs = self
            .state
            .cloud_hubs
            .clone()
            .ok_or_else(|| messages::service_not_ready(&Prerequisite::CloudNotConfigured))?;
        let tenant = agent
            .tenant(&self.state)
            .await
            .map_err(|_| messages::record_unavailable(aura_launch::wire::Phase::Authorize))?
            .ok_or_else(messages::sign_in_required)?;
        let caller = caller::caller(&self.state, &hubs, &agent, tenant).await;
        let provider = provider::BoxdProvider {
            hubs: Arc::clone(&hubs),
            hub_auth: Arc::clone(&self.state.hub_auth),
            tenant,
            owner: caller.owner.clone(),
        };
        Ok(Session {
            caller,
            provider: Arc::new(provider),
            store: hubs.launches.for_tenant(tenant),
            clock: Arc::new(HubsClock(Arc::clone(&hubs.clock))),
            entropy: Arc::new(SystemEntropy),
        })
    }

    async fn prerequisites(&self, _session: &Session) -> Prerequisites {
        let schema = self
            .state
            .accounts
            .schema_version()
            .await
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(SCHEMA_NEEDED);
        let release = match self.state.uploads.as_deref() {
            Some(store) => crate::routes::fleet::images::selected(store)
                .await
                .ok()
                .map(release),
            None => None,
        };
        Prerequisites { schema, release }
    }

    fn request_id(&self) -> String {
        hex::encode(SystemEntropy.bytes32().get(..16).unwrap_or_default())
    }
}

// Preserve the launch wire and its 401 for missing authorization. Device
// login is not a remedy for a delegated request or an unavailable store.
fn session_failure(error: &CloudHubError) -> LaunchFailure {
    match error {
        CloudHubError::Api(ApiError::Hub(HubAuthError::Unavailable) | ApiError::Database(_))
        | CloudHubError::SlotRefused
        | CloudHubError::Unavailable
        | CloudHubError::OrgShared(_) => messages::access_unavailable(),
        CloudHubError::Api(ApiError::Hub(_)) => messages::hub_delegation_required(),
        _ => messages::sign_in_required(),
    }
}

fn release(selected: crate::cloud_hubs::boxd::BuildSnapshot) -> Release {
    Release {
        build: selected.build,
        commit: selected.commit,
        sha256: selected.sha256,
        snapshot: Snapshot {
            id: selected.snapshot.id,
            name: selected.snapshot.name,
            version: selected.snapshot.version,
        },
    }
}

/// The cloud hubs' clock, in ms, so tests drive launches as they drive
/// hub making.
struct HubsClock(crate::cloud_hubs::Clock);

impl Clock for HubsClock {
    fn now_ms(&self) -> i64 {
        (self.0)()
    }
}

/// The operating system's random source.
struct SystemEntropy;

impl Entropy for SystemEntropy {
    fn bytes32(&self) -> [u8; 32] {
        use ring::rand::{SecureRandom, SystemRandom};
        let mut bytes = [0; 32];
        if SystemRandom::new().fill(&mut bytes).is_ok() {
            return bytes;
        }
        // The OS refused randomness, which it does not in practice. A
        // launch must still get distinct values: hash the time and a
        // counter, and say so.
        static FALLBACK: AtomicU64 = AtomicU64::new(0);
        tracing::error!(target: "aura_api::launch", "the system random source failed");
        let n = FALLBACK.fetch_add(1, Ordering::SeqCst);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        *blake3::hash(format!("{now}:{n}").as_bytes()).as_bytes()
    }
}
