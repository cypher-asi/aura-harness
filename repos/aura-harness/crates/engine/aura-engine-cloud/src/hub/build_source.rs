//! The cloud build the cloud hub runs: the one this hub gives its
//! machines ([`CloudHub::hub_build_source`]), named to aura-api when it
//! makes, refreshes or wakes the user's cloud hub
//! (`docs/aura-in-the-cloud.md` P6a, "The hub's build").
//!
//! ## Invariants
//!
//! - It is the build members get, by the record they fetch it by: the
//!   adopted provider or runner build, else the build pushed once to a
//!   runner. There is no separate hub build.
//! - A build machines get only by upload has no record a hub's machine
//!   could fetch, so there is none, and why is said.

use super::CloudHub;
use crate::build_cache::CachedBuild;
use crate::fleet::build_digest;

impl CloudHub {
    /// The record of the cloud build this hub gives its machines, which
    /// the user's cloud hub fetches and runs too.
    ///
    /// # Errors
    /// Why there is none: no cloud build, it doesn't read, or no build
    /// provider or runner holds it.
    pub async fn hub_build_source(&self) -> Result<CachedBuild, String> {
        let path = self
            .snapshots
            .binary_path()
            .ok_or_else(|| "this hub gives its machines no cloud build".to_string())?;
        let binary = tokio::fs::read(&path)
            .await
            .map_err(|err| format!("reading the cloud build {}: {err}", path.display()))?;
        let (binary, digest) = tokio::task::spawn_blocking(move || {
            let digest = build_digest(&binary);
            (binary, digest)
        })
        .await
        .map_err(|err| format!("hashing the cloud build: {err}"))?;
        self.fleet.build_source((&binary, &digest)).await
    }
}
