//! The cloud build the cloud hub runs: the one this hub gives its
//! machines ([`CloudHub::hub_build_source`]), named to aura-api when it
//! makes, refreshes or wakes the user's cloud hub
//! (`docs/aura-in-the-cloud.md` P6a, "The hub's build").
//!
//! ## Invariants
//!
//! - Only a matching adoption record from a provider or runner qualifies.
//!   A local build, even one pushed to a runner for members, does not.

use super::CloudHub;
use crate::build_cache::CachedBuild;
use crate::fleet::build_digest;

impl CloudHub {
    /// The record of the cloud build this hub gives its machines, which
    /// the user's cloud hub fetches and runs too.
    ///
    /// # Errors
    /// The cloud build is missing, unreadable or has no matching adoption record.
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
