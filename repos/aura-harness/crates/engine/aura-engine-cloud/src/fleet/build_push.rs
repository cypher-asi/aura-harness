//! Pushing the hub's build once into the merge queue runner's build cache
//! (`AURA_BUILD_SOURCE=cloud`, `docs/aura-in-the-cloud.md` P1), so every
//! machine fetches it inside boxd's network instead of getting its own
//! upload from this computer.
//!
//! The hub uploads the packed build and its manifest into the cache's
//! incoming folder on an awake runner of this install
//! (`build_cache::intake`), and the runner's node takes it in on the first
//! machine's fetch. N machines then cost one upload, not N.
//!
//! ## Invariants
//!
//! - One push per build at a time across the hub: placements that miss
//!   together wait for the one push and fetch what it pushed.
//! - Never with `AURA_BUILD_SOURCE=local`, never to the machine being
//!   given the build (a runner getting the hub's build fetches nothing
//!   from itself), and never to a runner asleep: a push wakes nothing.
//! - Only to a runner whose cache has the incoming folder, which only a
//!   node that takes pushes makes, so an older runner costs no wasted
//!   upload.
//! - A build the runner's index already holds with the hub's sha256 isn't
//!   uploaded again (a restarted hub).
//! - A pushed build machines then couldn't fetch is not pushed again
//!   ([`VmFleet::push_failed`]): its machines get the per-machine upload,
//!   as before.

use std::time::Duration;

use aura_config::BuildSource;
use parking_lot::Mutex;

use super::VmFleet;
use crate::boot::{BootReporter, BootStage};
use crate::build_cache::intake::{
    incoming_manifest, incoming_packed, PushedManifest, INCOMING_FOLDER,
};
use crate::build_cache::{
    capability, parse_key, CacheIndex, CachedBuild, CACHE_FOLDER, INDEX_FILE, KEY_FILE,
    MAX_INDEX_BYTES,
};
use crate::names::{LABEL_INSTALL, LABEL_ROLE};
use crate::provider::{MachineInfo, MachineStatus};
use crate::queue_runner::{LABEL_REPO, ROLE_QUEUE_RUNNER, RUNNER_HOME};

/// Longest the check of a runner's incoming folder may take.
const PROBE_TIMEOUT: Duration = Duration::from_secs(30);

/// What the fleet pushed.
#[derive(Debug, Default)]
pub(super) struct PushedBuilds {
    /// The build pushed last, which machines fetch
    pushed: Mutex<Option<CachedBuild>>,
    /// The build whose push machines couldn't fetch: not pushed again
    failed: Mutex<Option<String>>,
    /// Held across a push, so a build is pushed once
    pushing: tokio::sync::Mutex<()>,
}

impl VmFleet {
    /// The build pushed with digest `digest`, when one was.
    pub(super) fn pushed_build(&self, digest: &str) -> Option<CachedBuild> {
        self.pushed_builds
            .pushed
            .lock()
            .clone()
            .filter(|cached| cached.build == digest)
    }

    /// Machines couldn't fetch the pushed build `digest`: forget it and
    /// don't push it again.
    pub(super) fn push_failed(&self, digest: &str) {
        let mut pushed = self.pushed_builds.pushed.lock();
        if pushed.as_ref().is_some_and(|cached| cached.build == digest) {
            *pushed = None;
        }
        *self.pushed_builds.failed.lock() = Some(digest.to_string());
    }

    /// Push `binary`, the hub's build with digest `digest` and sha256
    /// `sha256`, once into an awake runner's cache for `machine` to fetch;
    /// what it fetches it by, or why not.
    pub(super) async fn push_build(
        &self,
        machine: &str,
        (binary, digest, sha256): (&[u8], &str, &str),
        stage: BootStage,
        boot: &BootReporter,
    ) -> Result<CachedBuild, String> {
        if self.settings.build_source == BuildSource::Local {
            return Err("AURA_BUILD_SOURCE is local".into());
        }
        if self.pushed_builds.failed.lock().as_deref() == Some(digest) {
            return Err(format!("a push of aura {digest} didn't reach machines"));
        }
        let _pushing = self.pushed_builds.pushing.lock().await;
        if let Some(cached) = self.pushed_build(digest) {
            return Ok(cached);
        }
        let runner = self.push_target(machine).await?;
        let cache = runner_cache(&runner)?;
        self.probe_incoming(&runner.name, &cache).await?;
        let key = self
            .read(&runner.name, &format!("{cache}/{KEY_FILE}"), 1024)
            .await?;
        let key = parse_key(&String::from_utf8_lossy(&key))
            .ok_or_else(|| "the runner cache's key doesn't read".to_string())?;
        if self.holds(&runner.name, &cache, digest, sha256).await {
            boot.log(
                stage,
                false,
                format!("the build cache on {} holds aura {digest}", runner.name),
            );
        } else {
            self.upload_to_cache(&runner.name, &cache, (binary, digest, sha256), stage, boot)
                .await?;
        }
        let cached = CachedBuild {
            build: digest.to_string(),
            commit: String::new(),
            sha256: sha256.to_string(),
            runner: runner.name.clone(),
            capability: capability(&key, digest),
            source: None,
        };
        *self.pushed_builds.pushed.lock() = Some(cached.clone());
        Ok(cached)
    }

    /// Whether the cache at `cache` on `runner` holds build `digest` with
    /// sha256 `sha256` already.
    async fn holds(&self, runner: &str, cache: &str, digest: &str, sha256: &str) -> bool {
        self.read(runner, &format!("{cache}/{INDEX_FILE}"), MAX_INDEX_BYTES)
            .await
            .map(|bytes| CacheIndex::parse(&bytes))
            .unwrap_or_default()
            .get(digest)
            .is_some_and(|record| record.sha256 == sha256)
    }

    /// The awake runner of this install to push to, other than `machine`:
    /// the first by name.
    async fn push_target(&self, machine: &str) -> Result<MachineInfo, String> {
        let selector = [
            format!("{LABEL_ROLE}={ROLE_QUEUE_RUNNER}"),
            format!("{LABEL_INSTALL}={}", self.settings.install),
        ];
        let mut runners: Vec<_> = self
            .provider
            .list(&selector)
            .await
            .map_err(|err| format!("listing the merge queue runners: {err}"))?
            .into_iter()
            .filter(|runner| runner.name != machine && runner.status == MachineStatus::Running)
            .collect();
        runners.sort_by(|a, b| a.name.cmp(&b.name));
        runners
            .into_iter()
            .next()
            .ok_or_else(|| "no awake merge queue runner to push the build to".to_string())
    }

    /// Whether the runner's node takes pushed builds: it made the cache's
    /// incoming folder.
    async fn probe_incoming(&self, runner: &str, cache: &str) -> Result<(), String> {
        let command = format!("test -d '{cache}/{INCOMING_FOLDER}'");
        let out = self
            .provider
            .exec(runner, &command, None, PROBE_TIMEOUT)
            .await
            .map_err(|err| format!("checking the build cache on {runner}: {err}"))?;
        if out.success() {
            return Ok(());
        }
        Err(format!(
            "the aura on {runner} doesn't take pushed builds yet"
        ))
    }

    /// Upload the packed build, then its manifest, into the cache at
    /// `cache` on `runner`.
    async fn upload_to_cache(
        &self,
        runner: &str,
        cache: &str,
        (binary, digest, sha256): (&[u8], &str, &str),
        stage: BootStage,
        boot: &BootReporter,
    ) -> Result<(), String> {
        let packed = self
            .packed_build(binary, digest)
            .await
            .map_err(|err| err.to_string())?;
        boot.log(
            stage,
            false,
            format!("push aura {digest} once to the build cache on {runner}"),
        );
        let turn = self
            .upload_turn(stage, boot)
            .await
            .map_err(|err| err.to_string())?;
        let path = format!("{cache}/{}", incoming_packed(digest));
        self.upload_packed(runner, &path, (&packed, digest), stage, boot)
            .await
            .map_err(|err| format!("pushing the build to {runner}: {err}"))?;
        drop(turn);
        let manifest = PushedManifest {
            build: digest.to_string(),
            sha256: sha256.to_string(),
            packed_size: packed.len() as u64,
        };
        let bytes = serde_json::to_vec(&manifest).map_err(|err| err.to_string())?;
        let path = format!("{cache}/{}", incoming_manifest(digest));
        self.provider
            .upload(runner, &path, bytes)
            .await
            .map_err(|err| format!("pushing the build's manifest to {runner}: {err}"))?;
        tracing::info!(%runner, %digest, "pushed the hub's build to the runner's build cache");
        Ok(())
    }

    /// `path` on `runner`, at most `max` bytes.
    async fn read(&self, runner: &str, path: &str, max: u64) -> Result<Vec<u8>, String> {
        self.provider
            .download(runner, path, max)
            .await
            .map_err(|err| format!("reading {path} on {runner}: {err}"))
    }
}

/// The build cache's folder on `runner`: next to its clone, under the
/// repo tag it is labelled with (`queue_runner::runner_spec`).
fn runner_cache(runner: &MachineInfo) -> Result<String, String> {
    let tag = runner
        .labels
        .get(LABEL_REPO)
        .filter(|tag| !tag.is_empty() && tag.bytes().all(|b| b.is_ascii_alphanumeric()))
        .ok_or_else(|| format!("the runner {} names no repository", runner.name))?;
    Ok(format!("{RUNNER_HOME}/{tag}/{CACHE_FOLDER}"))
}
