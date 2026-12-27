//! The live smoke check of cloud launch (`docs/cloud-boot/testing.md`,
//! section 5), run by `scripts/cloud-boot-smoke.sh` through the
//! `cloud_boot_smoke` example against the deployed API.
//!
//! It runs on the signed-in user's own account, which may already have
//! machines, and touches only the one machine it launches:
//!
//! - it signs in as the Aura app does (the user's `~/.aura`), or, with
//!   `AURA_SMOKE_HOME`, from a dedicated folder never inside `~/.aura`
//!   ([`check_home`]);
//! - when `AURA_SMOKE_ACCOUNT` is set, the signed-in ZID identity must be
//!   that one ([`check_account`]);
//! - it launches for a fresh throwaway member ([`throwaway_agent`]), so
//!   it never meets a real member's machine, and the launched machine
//!   must not be one the account had before ([`check_new`]);
//! - it destroys only that machine: once, when a step after the launch
//!   fails, and never retried; a launch that fails is left to the API's
//!   sweeper, and every failure names what may be left.

mod guard;
mod run;

pub use guard::{check_account, check_gone, check_home, check_new, SmokeError};
pub use run::{run, Smoke, StepTime};

use std::sync::Arc;

use aura_auth::AuthManager;

use crate::error::CloudResult;
use crate::provider::BootstrappedAgent;

/// A member id (64 hex) no real member has: the BLAKE3 hash of a fresh
/// random UUID, new for each run.
#[must_use]
pub fn throwaway_agent() -> String {
    let seed = uuid::Uuid::new_v4();
    blake3::hash(format!("aura-cloud-boot-smoke:{seed}").as_bytes())
        .to_hex()
        .to_string()
}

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
    provider
        .launch(
            name,
            agent,
            owner,
            install,
            None,
            &crate::BootReporter::none(),
        )
        .await
}

#[cfg(test)]
mod tests {
    use super::throwaway_agent;

    #[test]
    fn each_run_has_its_own_member() {
        let (one, two) = (throwaway_agent(), throwaway_agent());
        assert_ne!(one, two);
        for agent in [one, two] {
            assert_eq!(agent.len(), 64);
            assert!(agent.bytes().all(|b| b.is_ascii_hexdigit()));
        }
    }
}
