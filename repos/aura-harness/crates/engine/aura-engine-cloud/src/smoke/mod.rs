//! The live smoke check of cloud launch (`docs/cloud-boot/testing.md`,
//! section 5), run by `scripts/cloud-boot-smoke.sh` through the
//! `cloud_boot_smoke` example against the deployed API.
//!
//! It runs only on a disposable fixture account, and every guard is
//! checked before the first request that could change anything:
//!
//! - its sign-in lives in a dedicated folder, never the user's `~/.aura`
//!   ([`check_home`]);
//! - the signed-in ZID identity is the fixture named by
//!   `AURA_SMOKE_ACCOUNT` ([`check_account`]);
//! - the account has no machines at the start ([`check_empty`]);
//! - it destroys only the launch it made, and does not retry a
//!   destructive call: a failure prints the launch id and leaves cleanup to
//!   the API's sweeper.

mod guard;
mod run;

pub use guard::{check_account, check_empty, check_home, SmokeError};
pub use run::{run, StepTime};

use std::sync::Arc;

use aura_auth::AuthManager;

use crate::error::CloudResult;
use crate::provider::BootstrappedAgent;

/// Launch through the real client driver against the API at `origin`,
/// for tests that serve aura-launch's router in process.
///
/// # Errors
/// As the driver's launch.
#[doc(hidden)]
pub async fn launch_at(
    origin: &str,
    auth: Arc<AuthManager>,
    name: &str,
    agent: &str,
    owner: &str,
    install: &str,
) -> CloudResult<BootstrappedAgent> {
    let provider = crate::managed::ManagedProvider::at(auth, origin)?;
    provider.launch(name, agent, owner, install, None).await
}
