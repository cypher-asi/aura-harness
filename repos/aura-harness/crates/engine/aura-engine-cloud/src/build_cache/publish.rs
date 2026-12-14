//! Publishing the cloud build after each landing, on the merge queue
//! runner (`docs/merge-queue-runner.md` §3, "Cloud build cache"), and on
//! the build provider (`provider.rs`).
//!
//! The node ticks a [`Publisher`] every [`PUBLISH_EVERY`] while it hosts
//! a runner or a provider. A tick reads the tip of the target in the
//! runner's clone (a provider's mirror, fetched first), read-only: when
//! it is new, not built yet, and its `.aura/merge-queue.toml` names
//! `cloud_build` (only aura's repo does), it builds that commit and keeps
//! the build in the cache, keyed by its build id, then prunes the cache.
//!
//! ## Invariants
//!
//! - The build is hostile: it runs in the jail (`jail.rs`), as another
//!   user, without network, sudo, the node's environment or its home,
//!   from a clone the node made (`publish_build.rs`). It can't write the
//!   cache, its index or its keys, and never sees a GitHub token.
//! - Every git the node runs here, on the runner's clone, the provider's
//!   mirror and its own source clone, runs no hook or fsmonitor
//!   (`core.hooksPath=/dev/null`, `core.fsmonitor=false`).
//! - Only the newest tip is built; landings that come while one builds
//!   are coalesced into the next tick's tip. A tip is tried once, so a
//!   build that fails doesn't loop.
//! - The build runs at the lowest priority on half the CPUs, within
//!   [`BUILD_TIMEOUT`], killed with everything it started after it.
//! - Only a record the node attested counts as built (`attest.rs`), so a
//!   record from before attestations is built again once.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use aura_exec_merge_queue::runner::RunnerSpec;
use aura_exec_merge_queue::{cloud_build_in, resolve_target, CONFIG_PATH};
use parking_lot::Mutex;

use super::jail::{Jail, Lane};
use super::store::{Provenance, Published};
use super::{cache_dir, BuildRecord, CacheStore};

#[path = "publish_main.rs"]
mod main_channel;

/// How often the runner's node ticks the publisher.
pub const PUBLISH_EVERY: Duration = Duration::from_secs(30);
/// Longest one build may take.
pub const BUILD_TIMEOUT: Duration = Duration::from_secs(45 * 60);
/// Longest one git command may take.
const GIT_TIMEOUT: Duration = Duration::from_secs(5 * 60);
/// The build script, relative to the `cloud_build` folder.
pub const SCRIPT: &str = "scripts/build-cloud-binary.sh";

/// What a tick did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tick {
    /// Nothing new to build
    Idle,
    /// The tip's repo publishes no cloud build
    NotPublished,
    /// The tip was built and kept
    Published(BuildRecord),
    /// The tip's build failed, and why; it isn't tried again
    Failed(String),
}

/// The runner's publisher of cloud builds.
#[derive(Debug)]
pub struct Publisher {
    spec: RunnerSpec,
    store: Arc<CacheStore>,
    jail: Jail,
    timeout: Duration,
    /// The tip tried last
    tried: Mutex<Option<String>>,
    channel: main_channel::Channel,
    /// Whether it is a build provider's: it fetches its clone from origin
    /// each tick and builds requests (`provider.rs`, `request.rs`)
    mirror: bool,
}

impl Publisher {
    /// The publisher of the runner `spec` runs, its cache opened (and
    /// made) next to the runner's clone, building in `jail`. Blocking.
    ///
    /// # Errors
    /// The cache's folder or keys can't be made.
    pub fn open(spec: RunnerSpec, jail: Jail) -> std::io::Result<Self> {
        let dir = cache_dir(&spec);
        let store = Arc::new(CacheStore::open(&dir)?);
        // Builds used to run in a clone here, which they could write;
        // the jail's lanes replace it.
        let _ = std::fs::remove_dir_all(dir.join("src"));
        Ok(Self {
            spec,
            store,
            jail,
            timeout: BUILD_TIMEOUT,
            tried: Mutex::new(None),
            channel: main_channel::Channel::default(),
            mirror: false,
        })
    }

    /// The publisher of a build provider over the mirror `spec` names
    /// (`provider.rs`): it fetches the mirror from origin each tick, and
    /// builds requests before tips. Blocking.
    ///
    /// # Errors
    /// As [`Self::open`].
    pub fn provider(spec: RunnerSpec, jail: Jail) -> std::io::Result<Self> {
        let mut publisher = Self::open(spec, jail)?;
        publisher.mirror = true;
        publisher.channel = main_channel::Channel::for_provider(&publisher);
        Ok(publisher)
    }

    /// Whether it is a build provider's.
    #[must_use]
    pub const fn is_provider(&self) -> bool {
        self.mirror
    }

    /// This publisher with builds limited to `timeout` (tests).
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// The runner it publishes for.
    #[must_use]
    pub const fn spec(&self) -> &RunnerSpec {
        &self.spec
    }

    /// Its cache.
    #[must_use]
    pub fn store(&self) -> Arc<CacheStore> {
        Arc::clone(&self.store)
    }

    /// Where its builds run.
    #[must_use]
    pub const fn jail(&self) -> &Jail {
        &self.jail
    }

    /// Build and keep the target's tip when it is new; see [`Tick`]. A
    /// provider first fetches its mirror and builds the oldest pending
    /// request, if any, as this tick's work.
    pub async fn tick(&self) -> Tick {
        if self.mirror {
            match self.refresh().await {
                Ok(()) if self.channel.enabled => return self.channel.tick(self).await,
                Ok(()) => {}
                Err(why) => tracing::warn!(%why, "the build provider could not fetch origin"),
            }
            if self.channel.enabled {
                return Tick::Idle;
            }
            if let Some(tick) = self.serve_request().await {
                return tick;
            }
        }
        if !self.mirror && super::provider::provider_up(self.store.dir()) {
            return Tick::Idle;
        }
        let target = resolve_target(&self.spec.repo).await;
        let tip_ref = format!("refs/remotes/{}/{target}^{{commit}}", self.spec.remote);
        let Ok(tip) = git(&self.spec.repo, &["rev-parse", "--verify", &tip_ref]).await else {
            return Tick::Idle;
        };
        if self.tried.lock().as_deref() == Some(tip.as_str()) {
            return Tick::Idle;
        }
        *self.tried.lock() = Some(tip.clone());
        let built = self.store.attested();
        if built
            .builds
            .iter()
            .any(|r| r.commit == tip && r.delta.is_none())
        {
            return Tick::Idle;
        }
        let config = git(&self.spec.repo, &["show", &format!("{tip}:{CONFIG_PATH}")]).await;
        let Some(dir) = config.ok().and_then(|text| cloud_build_in(&text)) else {
            return Tick::NotPublished;
        };
        self.publish_tip(&tip, &target, &dir).await
    }

    /// Build and keep `tip` of `target`, made in folder `dir`.
    async fn publish_tip(&self, tip: &str, target: &str, dir: &str) -> Tick {
        tracing::info!(commit = %tip, %dir, "building the cloud build for the cache");
        let _ = self.store.set_building(Some(tip));
        let refspec = format!(
            "+refs/remotes/{}/{target}:refs/remotes/runner/{target}",
            self.spec.remote
        );
        let source = build::Source {
            commit: tip,
            refspec,
            bundle: None,
            delta: None,
            dir,
            lane: Lane::Tips,
        };
        let tick = match self.build(source).await {
            Ok(built) => {
                let provenance = Provenance {
                    toolchain: built.toolchain,
                    ..Provenance::default()
                };
                self.keep(tip, None, dir, built.binary, provenance).await
            }
            Err(why) => Tick::Failed(why),
        };
        let _ = self.store.set_building(None);
        match &tick {
            Tick::Published(record) => {
                tracing::info!(build = %record.build, commit = %tip, "published the cloud build");
            }
            Tick::Failed(why) => {
                tracing::warn!(commit = %tip, %why, "could not publish the cloud build");
            }
            Tick::Idle | Tick::NotPublished => {}
        }
        tick
    }

    /// Keep the build at `binary`, of `commit` (with the delta `delta`)
    /// in `dir`, in the cache.
    pub(super) async fn keep(
        &self,
        commit: &str,
        delta: Option<String>,
        dir: &str,
        binary: PathBuf,
        provenance: Provenance,
    ) -> Tick {
        let store = Arc::clone(&self.store);
        let (commit, dir) = (commit.to_string(), dir.to_string());
        let provenance = Provenance {
            delta,
            ..provenance
        };
        let kept = tokio::task::spawn_blocking(move || {
            store.publish_as(
                Published {
                    commit: &commit,
                    dir: &dir,
                    binary: &binary,
                    now_ms: aura_core_types::time::now_ms(),
                },
                provenance,
            )
        })
        .await;
        match kept {
            Ok(Ok(record)) => Tick::Published(record),
            Ok(Err(err)) => Tick::Failed(format!("keeping the build: {err}")),
            Err(err) => Tick::Failed(format!("keeping the build: {err}")),
        }
    }

    /// Fetch the mirror's branches from origin, pruning gone ones.
    async fn refresh(&self) -> Result<(), String> {
        let remote = self.spec.remote.as_str();
        git(&self.spec.repo, &["fetch", "--prune", "--no-tags", remote]).await?;
        Ok(())
    }
}

/// `git -C dir args`'s trimmed stdout, running no hook or fsmonitor of
/// the repository's.
pub(super) async fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    git_with(dir, args, &[]).await
}

/// [`git`] with `env` set for it.
pub(super) async fn git_with(
    dir: &Path,
    args: &[&str],
    env: &[(&str, &str)],
) -> Result<String, String> {
    let run = tokio::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(crate::delta::NO_REPO_PROGRAMS)
        .args(args)
        .envs(env.iter().copied())
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(GIT_TIMEOUT, run)
        .await
        .map_err(|_| format!("git {args:?} took too long"))?
        .map_err(|e| format!("git {args:?}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[path = "publish_build.rs"]
mod build;

#[path = "publish_request.rs"]
mod serve;

#[cfg(test)]
#[path = "publish_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "publish_isolation_tests.rs"]
mod isolation_tests;
