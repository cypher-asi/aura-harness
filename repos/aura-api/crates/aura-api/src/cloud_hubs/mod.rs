//! Making each user's cloud hub in the one boxd account aura-api's key
//! belongs to, irrespective of any local account.
//! (`repos/aura-harness/docs/aura-in-the-cloud.md` section 4,
//! "Activation", and `docs/cloud-isolation.md`).
//!
//! The desktop calls `POST /v1/hub/cloud` with the user's own zauth
//! token, and again every few seconds until the hub is made: a Vercel
//! Function does no work after it answers, so each request runs steps
//! for up to [`BUDGET`] and saves where it got to ([`Making`]).
//!
//! # Invariants
//!
//! - The production Boxd key never leaves aura-api.
//! - One hub per user: one [`Making`] row per user, one machine name per
//!   user ([`machine_name`]), labelled `aura.role=hub` and
//!   `aura.user=<id>`, and a machine of that name that isn't so labelled
//!   is refused, never taken.
//! - The hub's machine is private and isolated. It gets no boxd key of
//!   its own (C34): boxd lets no API key mint one, so it places no
//!   machines and says so where it would need one.
//! - The hub gets no ZID session, no boxd key, no service key and no
//!   `DATABASE_URL`: only a grant for its own Ed25519 key, written for
//!   the caller with their own fresh sign-in, so everything it sends
//!   aura-api carries its owner's token (`docs/cloud-isolation.md` D1,
//!   D3, D4, I3).
//! - Only the API selects a release for the verified user. It looks up a
//!   private build provider or queue runner and verifies the artifact hash.
//!   No capability is stored in the make row or sent back to the device.
//! - Keep the existing single-user guard until tenant isolation is proven.
//! - A step that fails for good cleans up what the attempt made: the
//!   machine, its `hubs` row and its grant. A clean-up
//!   that can't finish is retried by the next request.
//! - At most [`STARTS_PER_DAY`] new attempts per user a day.

mod admit;
pub mod boxd;
mod build_step;
#[doc(hidden)]
pub mod fake;
pub mod grpc;
pub mod making;
pub mod recovery;
pub mod release;
mod run;
pub mod scripts;
mod sleep;
mod steps;
pub mod store;

pub use aura_hub_client::CloudBuildSource;
pub use boxd::{Boxd, BoxdError, ExecOut, NewHubVm, Vm, VmStatus};
pub use making::{machine_name, BuildNamed, MakeState, Making, Step, DEADLINE_MS, STARTS_PER_DAY};
pub use store::{Makings, MemoryMakings, PgMakings, CLOUD_HUB_MAKES};

use crate::auth::Caller;
use crate::config::CloudHubConfig;
use crate::hub_auth::{HubAuth, HubGrants};
use crate::hubs::Hubs;
use aura_db::{DbError, Tenant};
use std::sync::Arc;
use std::time::Duration;

/// How long one request runs steps: under aura-api's 30 s request limit.
pub const BUDGET: Duration = Duration::from_secs(18);
/// How long a request holds the right to run steps; past the request
/// limit, so a request cut off mid-step gives it up on its own.
pub const LEASE_MS: i64 = 35_000;
/// The hub machine's size: 2 vCPUs, 8 GiB (C5).
pub const HUB_SIZE: &str = "2x8";

/// The clock, in ms since the epoch; tests move it.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// The system clock.
#[must_use]
pub fn system_clock() -> Clock {
    Arc::new(crate::routes::hub::now_ms)
}

/// Making cloud hubs: the central account's boxd and the rows.
pub struct CloudHubs {
    /// Explicit, server-only managed workspace enrollment.
    pub recovery: recovery::Recovery,
    /// Account VM spend only. Never authorizes fleet or repository operations.
    pub vm_accounts: std::collections::HashSet<String>,
    /// Private server release catalog. No default release across identities.
    pub releases: Option<crate::config::Secret>,
    /// Operator-approved tenant fleet slots.
    pub slots: Option<crate::config::Secret>,
    /// Opt in only on disposable infrastructure.
    pub coordinator_slots: bool,
    pub boxd: Arc<dyn Boxd>,
    pub makings: Arc<dyn Makings>,
    /// Each tenant's launch record (`/v1/cloud/launches`), sharing
    /// `account_vms` with [`Self::makings`].
    pub launches: Arc<dyn crate::launches::LaunchStores>,
    /// aura-api's public origin, which the hub's grant names.
    pub api_origin: String,
    pub clock: Clock,
    /// How long one request runs steps ([`BUDGET`]).
    pub budget: Duration,
}

/// Who a request makes the hub for, and the rows it touches.
pub struct Owner<'a> {
    pub tenant: Tenant,
    pub caller: &'a Caller,
    pub hubs: &'a dyn Hubs,
    pub grants: &'a dyn HubGrants,
    pub hub_auth: &'a HubAuth,
}

/// Why a request couldn't make or end the hub.
#[derive(Debug, thiserror::Error)]
pub enum MakeError {
    /// The database.
    #[error(transparent)]
    Db(#[from] DbError),
    /// [`STARTS_PER_DAY`] attempts already started in the last day.
    #[error(
        "{STARTS_PER_DAY} cloud hubs were started for you in the last day; try again tomorrow"
    )]
    TooMany,
    /// The hub couldn't be cleaned up; it says what is left.
    #[error("{0}")]
    Cleanup(String),
    /// The build the caller named can't be fetched by a hub: its holder
    /// isn't a private build provider or runner of aura-api's boxd
    /// account. Nothing was made and no attempt was counted.
    #[error("the cloud build you named can't be used for your hub: {0}")]
    BuildRefused(String),
    /// Another user's hub runs in the same boxd account, whose keys reach
    /// every hub there. Nothing was made and no attempt was counted.
    #[error(
        "another user's cloud hub ({0}) runs in aura-api's boxd account, whose keys reach every \
         hub machine there; a second user's hub waits for an account or org per user"
    )]
    OrgShared(String),
    /// boxd couldn't be reached (`transient`: try again later), or
    /// failed.
    #[error("{why}")]
    Boxd { why: String, transient: bool },
}

impl From<BoxdError> for MakeError {
    fn from(error: BoxdError) -> Self {
        Self::Boxd {
            transient: error.is_transient(),
            why: error.to_string(),
        }
    }
}

impl CloudHubs {
    /// Cloud hubs over boxd's live API with the central key in `config`,
    /// their rows in `pool`, granting hubs for aura-api at `api_origin`.
    ///
    /// # Errors
    /// [`BoxdError`] when the boxd client can't be built.
    pub fn live(
        config: &CloudHubConfig,
        pool: aura_db::PgPool,
        api_origin: &str,
    ) -> Result<Self, BoxdError> {
        Ok(Self {
            vm_accounts: config
                .vm_accounts
                .as_ref()
                .map(|value| serde_json::from_str(value.expose()))
                .transpose()
                .map_err(|_| BoxdError::PermissionDenied {
                    op: "VM account configuration",
                })?
                .unwrap_or_default(),
            releases: config.releases.clone(),
            slots: config.slots.clone(),
            recovery: recovery::Recovery::configured(config.recovery_seed.as_ref())?,
            coordinator_slots: false,
            boxd: Arc::new(grpc::GrpcBoxd::new(config)?),
            makings: Arc::new(PgMakings::new(pool.clone())),
            launches: Arc::new(crate::launches::PgLaunches::new(pool)),
            api_origin: api_origin.to_string(),
            clock: system_clock(),
            budget: BUDGET,
        })
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }
}

#[cfg(test)]
mod refresh_tests;
#[cfg(test)]
mod sleep_tests;
#[cfg(test)]
mod tests;
