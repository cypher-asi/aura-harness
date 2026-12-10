//! Publishing the cloud build after each landing, on the merge queue
//! runner (`docs/merge-queue-runner.md` §3, "Cloud build cache").
//!
//! The runner's node ticks a [`Publisher`] every [`PUBLISH_EVERY`] while
//! it hosts a runner. A tick reads the tip of the target in the runner's
//! clone, read-only: when it is new, not in the cache, and its
//! `.aura/merge-queue.toml` names `cloud_build` (only aura's repo does),
//! it builds that commit and keeps the build in the cache, keyed by its
//! build id, then prunes the cache.
//!
//! ## Invariants
//!
//! - The build runs in the cache's own clone (`builds/src`), fetched by
//!   path from the runner's clone: it never changes the queue's refs,
//!   worktrees or cache, and needs no network or credential.
//! - Only the newest tip is built; landings that come while one builds
//!   are coalesced into the next tick's tip. A tip is tried once, so a
//!   build that fails doesn't loop.
//! - The build runs at the lowest priority (`nice -n 19`) on half the
//!   CPUs, within [`BUILD_TIMEOUT`], killed with its process after it.
//!   Landings keep the machine first.
//! - What a tick publishes is only ever written to the runner's disk.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use aura_exec_merge_queue::runner::RunnerSpec;
use aura_exec_merge_queue::{cloud_build_in, resolve_target, CONFIG_PATH};
use parking_lot::Mutex;

use super::store::Published;
use super::{cache_dir, BuildRecord, CacheStore};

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
    timeout: Duration,
    /// The tip tried last
    tried: Mutex<Option<String>>,
    /// Whether it is a build provider's: it fetches its clone from origin
    /// each tick and builds requests (`provider.rs`, `request.rs`)
    mirror: bool,
}

impl Publisher {
    /// The publisher of the runner `spec` runs, its cache opened (and
    /// made) next to the runner's clone. Blocking.
    ///
    /// # Errors
    /// The cache's folder or key can't be made.
    pub fn open(spec: RunnerSpec) -> std::io::Result<Self> {
        let store = Arc::new(CacheStore::open(&cache_dir(&spec))?);
        Ok(Self {
            spec,
            store,
            timeout: BUILD_TIMEOUT,
            tried: Mutex::new(None),
            mirror: false,
        })
    }

    /// The publisher of a build provider over the mirror `spec` names
    /// (`provider.rs`): it fetches the mirror from origin each tick, and
    /// builds requests before tips. Blocking.
    ///
    /// # Errors
    /// As [`Self::open`].
    pub fn provider(spec: RunnerSpec) -> std::io::Result<Self> {
        let mut publisher = Self::open(spec)?;
        publisher.mirror = true;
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

    /// Build and keep the target's tip when it is new; see [`Tick`]. A
    /// provider first fetches its mirror and builds the oldest pending
    /// request, if any, as this tick's work.
    pub async fn tick(&self) -> Tick {
        if self.mirror {
            if let Err(why) = self.refresh().await {
                tracing::warn!(%why, "the build provider could not fetch origin");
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
        if self.store.index().builds.iter().any(|r| r.commit == tip) {
            return Tick::Idle;
        }
        let config = git(&self.spec.repo, &["show", &format!("{tip}:{CONFIG_PATH}")]).await;
        let Some(dir) = config.ok().and_then(|text| cloud_build_in(&text)) else {
            return Tick::NotPublished;
        };
        tracing::info!(commit = %tip, %dir, "building the cloud build for the cache");
        let _ = self.store.set_building(Some(&tip));
        let built = self.build(&tip, &target, &dir).await;
        let tick = match built {
            Ok(binary) => self.publish(&tip, &dir, binary).await,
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

    /// Keep the build at `binary`, of `commit` in `dir`, in the cache.
    async fn publish(&self, commit: &str, dir: &str, binary: PathBuf) -> Tick {
        let store = Arc::clone(&self.store);
        let (commit, dir) = (commit.to_string(), dir.to_string());
        let kept = tokio::task::spawn_blocking(move || {
            store.publish(Published {
                commit: &commit,
                dir: &dir,
                binary: &binary,
                now_ms: aura_core_types::time::now_ms(),
            })
        })
        .await;
        match kept {
            Ok(Ok(record)) => Tick::Published(record),
            Ok(Err(err)) => Tick::Failed(format!("keeping the build: {err}")),
            Err(err) => Tick::Failed(format!("keeping the build: {err}")),
        }
    }

    /// Build `commit` of the runner's `target` in folder `dir` of the
    /// cache's clone; where the build is.
    async fn build(&self, commit: &str, target: &str, dir: &str) -> Result<PathBuf, String> {
        let src = self.checkout(commit, target).await?;
        self.run_script(&src, dir, commit).await
    }

    /// Run the build script of folder `dir` of the checkout at `src`, made
    /// from `commit`; where the build is.
    pub(super) async fn run_script(
        &self,
        src: &Path,
        dir: &str,
        commit: &str,
    ) -> Result<PathBuf, String> {
        let script = src.join(dir).join(SCRIPT);
        if !script.is_file() {
            return Err(format!("{} has no {SCRIPT}", src.join(dir).display()));
        }
        let staging = self.store.dir().join("staging");
        tokio::fs::create_dir_all(&staging)
            .await
            .map_err(|e| format!("creating {}: {e}", staging.display()))?;
        let out = staging.join("aura");
        let _ = tokio::fs::remove_file(&out).await;
        let run = BuildRun {
            script: &script,
            out: &out,
            commit,
            log: &self.store.dir().join("build.log"),
            timeout: self.timeout,
        };
        run.go().await?;
        Ok(out)
    }

    /// The cache's clone, at `commit` of the runner's `target`, with no
    /// change to its tracked files and no untracked file that isn't
    /// ignored (its `target/` stays warm).
    async fn checkout(&self, commit: &str, target: &str) -> Result<PathBuf, String> {
        let src = self.store.dir().join("src");
        let origin = self.spec.repo.display().to_string();
        if !src.join(".git").exists() {
            let dest = src.display().to_string();
            git(
                self.store.dir(),
                &["clone", "--no-checkout", &origin, &dest],
            )
            .await?;
        }
        let refspec = format!(
            "+refs/remotes/{}/{target}:refs/remotes/runner/{target}",
            self.spec.remote
        );
        git(&src, &["fetch", "--no-tags", &origin, &refspec]).await?;
        git(&src, &["checkout", "-q", "-f", "--detach", commit]).await?;
        git(&src, &["clean", "-fdq"]).await?;
        Ok(src)
    }
}

impl Publisher {
    /// Fetch the mirror's branches from origin, pruning gone ones.
    async fn refresh(&self) -> Result<(), String> {
        let remote = self.spec.remote.as_str();
        git(&self.spec.repo, &["fetch", "--prune", "--no-tags", remote]).await?;
        Ok(())
    }

    /// The cache's clone at `commit`, which origin's branches (as the
    /// mirror has them) or the bundle at `bundle` hold.
    pub(super) async fn checkout_any(
        &self,
        commit: &str,
        bundle: Option<&Path>,
    ) -> Result<PathBuf, String> {
        let src = self.store.dir().join("src");
        let origin = self.spec.repo.display().to_string();
        if !src.join(".git").exists() {
            let dest = src.display().to_string();
            git(
                self.store.dir(),
                &["clone", "--no-checkout", &origin, &dest],
            )
            .await?;
        }
        let refspec = format!("+refs/remotes/{}/*:refs/remotes/runner/*", self.spec.remote);
        git(&src, &["fetch", "--no-tags", &origin, &refspec]).await?;
        if let Some(bundle) = bundle {
            let bundle = bundle.display().to_string();
            git(&src, &["fetch", "--no-tags", &bundle]).await?;
        }
        git(&src, &["checkout", "-q", "-f", "--detach", commit]).await?;
        git(&src, &["clean", "-fdq"]).await?;
        Ok(src)
    }
}

/// One run of the build script.
struct BuildRun<'a> {
    script: &'a Path,
    out: &'a Path,
    commit: &'a str,
    log: &'a Path,
    timeout: Duration,
}

impl BuildRun<'_> {
    /// Run it, its output in its log.
    async fn go(&self) -> Result<(), String> {
        let log = std::fs::File::create(self.log)
            .map_err(|e| format!("creating {}: {e}", self.log.display()))?;
        let err_log = log
            .try_clone()
            .map_err(|e| format!("opening {}: {e}", self.log.display()))?;
        let jobs = std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).max(1));
        let mut child = tokio::process::Command::new("nice")
            .args(["-n", "19", "bash"])
            .arg(self.script)
            .env("AURA_CLOUD_BINARY_OUT", self.out)
            .env("AURA_GIT_SHA", self.commit.get(..12).unwrap_or(self.commit))
            .env("CARGO_BUILD_JOBS", jobs.to_string())
            .stdin(std::process::Stdio::null())
            .stdout(log)
            .stderr(err_log)
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("running {}: {e}", self.script.display()))?;
        let status = tokio::time::timeout(self.timeout, child.wait())
            .await
            .map_err(|_| format!("took longer than {} s", self.timeout.as_secs()))?
            .map_err(|e| format!("waiting for {}: {e}", self.script.display()))?;
        if !status.success() {
            return Err(format!("{status}; see {}", self.log.display()));
        }
        if !self.out.is_file() {
            return Err(format!("the script left no {}", self.out.display()));
        }
        Ok(())
    }
}

/// `git -C dir args`'s trimmed stdout.
async fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let run = tokio::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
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

#[path = "publish_request.rs"]
mod serve;

#[cfg(test)]
#[path = "publish_tests.rs"]
mod tests;
