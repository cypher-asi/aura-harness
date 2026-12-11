//! Adopting the cloud build from the build provider
//! (`AURA_BUILD_SOURCE=cloud`, `docs/aura-in-the-cloud.md` P2): the hub's
//! source tree as the provider gets it (`crate::delta::request_source`),
//! its build looked up by [`BuildKey`], and requested when the provider
//! lacks it.
//!
//! ## Invariants
//!
//! - Only this install's provider for the tree's repository, woken when
//!   it sleeps: a provider, unlike the runner, exists to be asked.
//! - A request writes its delta and bundle first and its request file
//!   last, so the provider never reads a request before its files.
//! - Only a record the provider's node attested counts as its build; a
//!   build is installed only after the same checks as a runner's
//!   (`adopt.rs`'s `take` and `install`); a failed or timed-out request is a miss,
//!   and the caller tries the runner's cache, then builds here.

use std::path::Path;
use std::time::Instant;

use aura_exec_merge_queue::forge::origin_slug;
use aura_exec_merge_queue::resolve_target;

use super::{Adopter, GIT_TIMEOUT};
use crate::build_cache::key::BuildKey;
use crate::build_cache::provider::provider_spec;
use crate::build_cache::request::{
    bundle_path, delta_path, outcome_path, request_path, BuildRequest, RequestOutcome,
};
use crate::build_cache::{
    cache_dir, BuildRecord, CacheIndex, CachedBuild, INDEX_FILE, MAX_INDEX_BYTES,
};
use crate::build_provider::find_provider;
use crate::delta::RequestSource;
use crate::provider::{MachineInfo, MachineStatus};
use crate::queue_runner::is_asleep;

/// Longest a woken provider may take to say it runs.
const WAKE_WAIT: std::time::Duration = std::time::Duration::from_secs(3 * 60);
/// Most bytes of an outcome file read.
const MAX_OUTCOME_BYTES: u64 = 64 * 1024;

impl Adopter {
    /// Install the provider's build of the source tree at `root` as the
    /// cloud build at `out`, asking for it when the provider lacks it.
    ///
    /// # Errors
    /// Why not: the caller tries the runner's cache next.
    pub(super) async fn adopt_from_provider(
        &self,
        root: &Path,
        out: &Path,
    ) -> Result<CachedBuild, String> {
        let repo = origin_slug(root)
            .await
            .ok_or_else(|| "the source tree's origin isn't on GitHub".to_string())?
            .to_string();
        let machine = self.awake_provider(&repo).await?;
        let target = resolve_target(root).await;
        let source = read_source(root, &target).await?;
        let key = match &source.delta {
            Some(delta) => BuildKey::with_delta(&source.head, delta, &source.dir),
            None => BuildKey::commit(&source.head, &source.dir),
        };
        let cache = cache_dir(&provider_spec(&machine.name, &repo));
        let record = match self.provider_record(&machine.name, &cache, &key).await {
            Some(record) => record,
            None => {
                self.request_build(&machine.name, &cache, &key, &source)
                    .await?
            }
        };
        let shown = if key.delta.is_some() {
            "provider (delta)"
        } else {
            "provider"
        };
        tracing::info!(build = %record.build, key = %key.shown(), "adopting the build provider's cloud build");
        self.take(&machine, &cache, record, out, Some(shown)).await
    }

    /// This install's provider for `repo`, woken when it sleeps.
    async fn awake_provider(&self, repo: &str) -> Result<MachineInfo, String> {
        let machine = find_provider(self.provider.as_ref(), &self.install, repo)
            .await
            .map_err(|e| format!("listing the build provider: {e}"))?
            .ok_or_else(|| format!("no build provider for {repo}"))?;
        if machine.status == MachineStatus::Running {
            return Ok(machine);
        }
        if !is_asleep(&machine.status) {
            return Err(format!(
                "the build provider {} is {:?}",
                machine.name, machine.status
            ));
        }
        self.provider
            .wake(&machine.name)
            .await
            .map_err(|e| format!("waking the build provider: {e}"))?;
        let started = Instant::now();
        loop {
            let now = self
                .provider
                .get(&machine.name)
                .await
                .map_err(|e| format!("reading the build provider: {e}"))?
                .ok_or_else(|| format!("the build provider {} is gone", machine.name))?;
            if now.status == MachineStatus::Running {
                return Ok(now);
            }
            if started.elapsed() >= WAKE_WAIT {
                return Err(format!("the build provider {} didn't wake", machine.name));
            }
            tokio::time::sleep(self.poll.min(std::time::Duration::from_secs(5))).await;
        }
    }

    /// The provider's build of `key`, when its index has one its node
    /// attested.
    async fn provider_record(
        &self,
        machine: &str,
        cache: &Path,
        key: &BuildKey,
    ) -> Option<BuildRecord> {
        let bytes = self
            .read(machine, &cache.join(INDEX_FILE), MAX_INDEX_BYTES)
            .await
            .ok()?;
        let attest_key = self.attest_key(machine, cache).await.ok()?;
        CacheIndex::parse(&bytes)
            .attested(&attest_key)
            .by_key(&key.commit, key.delta.as_deref(), &key.dir)
            .cloned()
    }

    /// Ask the provider for `key`'s build and wait for it.
    async fn request_build(
        &self,
        machine: &str,
        cache: &Path,
        key: &BuildKey,
        source: &RequestSource,
    ) -> Result<BuildRecord, String> {
        let id = key.id();
        let outcome = self.outcome(machine, cache, &id).await;
        if let Some(RequestOutcome::Failed { why }) = outcome {
            return Err(format!(
                "the build provider couldn't build {}: {why}",
                key.shown()
            ));
        }
        if outcome.is_none() {
            self.send_request(machine, cache, key, source).await?;
            tracing::info!(key = %key.shown(), %machine, "asked the build provider for the cloud build");
        }
        let started = Instant::now();
        loop {
            match self.outcome(machine, cache, &id).await {
                Some(RequestOutcome::Built { .. }) => {
                    return self
                        .provider_record(machine, cache, key)
                        .await
                        .ok_or_else(|| "the provider built it but its index lacks it".to_string());
                }
                Some(RequestOutcome::Failed { why }) => {
                    return Err(format!(
                        "the build provider couldn't build {}: {why}",
                        key.shown()
                    ));
                }
                None if started.elapsed() >= self.request_wait => {
                    return Err(format!(
                        "the build provider didn't build {} in time",
                        key.shown()
                    ));
                }
                None => tokio::time::sleep(self.poll).await,
            }
        }
    }

    /// Write `key`'s request on `machine`: its delta and bundle, then the
    /// request itself.
    async fn send_request(
        &self,
        machine: &str,
        cache: &Path,
        key: &BuildKey,
        source: &RequestSource,
    ) -> Result<(), String> {
        let id = key.id();
        let files = [
            (delta_path(&id), source.delta.clone()),
            (bundle_path(&id), source.bundle.clone()),
        ];
        for (path, bytes) in files {
            if let Some(bytes) = bytes {
                self.write(machine, &cache.join(path), bytes).await?;
            }
        }
        let request = BuildRequest {
            key: key.clone(),
            bundle: source.bundle.is_some(),
            requested_ms: aura_core_types::time::now_ms(),
        };
        let json = serde_json::to_vec(&request).map_err(|e| e.to_string())?;
        self.write(machine, &cache.join(request_path(&id)), json)
            .await
    }

    /// How request `id` ended, when it has.
    async fn outcome(&self, machine: &str, cache: &Path, id: &str) -> Option<RequestOutcome> {
        let bytes = self
            .read(machine, &cache.join(outcome_path(id)), MAX_OUTCOME_BYTES)
            .await
            .ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Write `bytes` at `path` on `machine`.
    async fn write(&self, machine: &str, path: &Path, bytes: Vec<u8>) -> Result<(), String> {
        let shown = path.display().to_string();
        self.provider
            .upload(machine, &shown, bytes)
            .await
            .map(|_| ())
            .map_err(|e| format!("writing {shown} on {machine}: {e}"))
    }
}

/// The source tree at `root` as the provider gets it.
async fn read_source(root: &Path, target: &str) -> Result<RequestSource, String> {
    let (dir, target) = (root.to_path_buf(), target.to_string());
    let read = tokio::task::spawn_blocking(move || crate::delta::request_source(&dir, &target));
    tokio::time::timeout(GIT_TIMEOUT, read)
        .await
        .map_err(|_| "reading the source tree took too long".to_string())?
        .map_err(|e| format!("reading the source tree: {e}"))?
        .map_err(|e| e.to_string())
}

#[cfg(test)]
#[path = "adopt_provider_tests.rs"]
mod tests;
