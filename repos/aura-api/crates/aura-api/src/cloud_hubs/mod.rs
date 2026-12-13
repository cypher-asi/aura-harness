//! Making each user's cloud hub in Aura's one central boxd account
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
//! - The central account's key (`BOXD_API_KEY`) is used only here; it
//!   never goes to a device or a hub, and nothing logs it.
//! - One hub per user: one [`Making`] row per user, one machine name per
//!   user ([`machine_name`]), labelled `aura.role=hub` and
//!   `aura.user=<id>`, and a machine of that name that isn't so labelled
//!   is refused, never taken.
//! - The hub's machine is private and isolated; its own key is an
//!   `org`-kind key, handed over on `Exec` stdin only after the fence
//!   check shows it can't get, list or `Exec` on that machine. The key's
//!   secret is never stored.
//! - The hub gets no zID session, no service key and no `DATABASE_URL`:
//!   only a grant for its own key, written for the caller with their own
//!   fresh sign-in (`docs/cloud-isolation.md` D1, D3, D4, I3).
//! - The build is the cloud build the caller's desktop gives its machines
//!   (a [`CloudBuildSource`] on each make): the hub runs the same build
//!   as the user's members. It is fetched only from a shared build
//!   provider or merge queue runner of the central org, whose domain
//!   aura-api reads from boxd itself, and checked by sha256 on the
//!   machine. Its capability is never stored.
//! - A hub runs a build its user chose only while it is the only user's
//!   hub in the org: its `org`-kind key reaches every shared machine
//!   there, so a second user's hub is refused ([`MakeError::OrgShared`])
//!   until an org per user or label-scoped keys
//!   (`docs/cloud-isolation.md` §4).
//! - A step that fails for good cleans up what the attempt made: the
//!   machine, the hub's keys, its `hubs` row and its grant. A clean-up
//!   that can't finish is retried by the next request.
//! - At most [`STARTS_PER_DAY`] new attempts per user a day.

mod admit;
pub mod boxd;
mod build_step;
#[doc(hidden)]
pub mod fake;
pub mod grpc;
pub mod making;
mod run;
pub mod scripts;
mod sleep;
mod steps;
pub mod store;

pub use aura_hub_client::CloudBuildSource;
pub use boxd::{Boxd, BoxdError, ExecOut, KeyInfo, MintedKey, NewHubVm, Vm, VmStatus};
pub use making::{
    key_name, machine_name, BuildNamed, MakeState, Making, Step, DEADLINE_MS, STARTS_PER_DAY,
};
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
/// How long the hub's own boxd key lasts: 90 days.
pub const HUB_KEY_LIFETIME: Duration = Duration::from_secs(90 * 24 * 60 * 60);

/// The clock, in ms since the epoch; tests move it.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// The system clock.
#[must_use]
pub fn system_clock() -> Clock {
    Arc::new(crate::routes::hub::now_ms)
}

/// Making cloud hubs: the central account's boxd and the rows.
pub struct CloudHubs {
    pub boxd: Arc<dyn Boxd>,
    pub makings: Arc<dyn Makings>,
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
    /// isn't a shared build provider or runner of the org. Nothing was
    /// made and no attempt was counted.
    #[error("the cloud build you named can't be used for your hub: {0}")]
    BuildRefused(String),
    /// Another user's hub runs in the org, so this hub's key would reach
    /// their machines. Nothing was made and no attempt was counted.
    #[error(
        "another user's cloud hub ({0}) runs in Aura's boxd org, and a hub's key reaches every \
         shared machine there; a second user's hub waits for an org per user"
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
            boxd: Arc::new(grpc::GrpcBoxd::new(config)?),
            makings: Arc::new(PgMakings::new(pool)),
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
