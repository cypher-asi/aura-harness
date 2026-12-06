//! Adopting a build the merge queue runner published (`build_cache`)
//! as the hub's cloud build, instead of compiling one here.
//!
//! A machine runs only the hub's cloud build, and a build made on the
//! runner is never byte-identical to one made here. So when the hub's
//! source tree is clean at a commit the runner built, the hub takes the
//! runner's build of that commit as its own: its build id is then the
//! cached build's, and new machines fetch it from the runner instead of
//! an upload from this computer.
//!
//! ## Invariants
//!
//! - Only a clean tree is adopted for, at its exact `HEAD`, and only a
//!   build made in the same folder of the repo.
//! - Only this install's runner, and only while it is awake: adoption
//!   never wakes or makes a machine.
//! - The build is installed only once its blake3 digest is its build id
//!   and its sha256 is the one the index names, through a temporary file
//!   and a rename. Every miss or failure says why, and the caller builds
//!   here as before.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use aura_exec_merge_queue::forge::origin_slug;

use crate::build_cache::store::{unpack, write_replacing};
use crate::build_cache::{
    cache_dir, capability, packed_file, parse_key, sha256_hex, sidecar_path, BuildRecord,
    CacheIndex, CachedBuild, INDEX_FILE, KEY_FILE, MAX_INDEX_BYTES, MAX_PACKED_DOWNLOAD,
};
use crate::names::{repo_tag, LABEL_INSTALL, LABEL_ROLE};
use crate::provider::{MachineInfo, MachineStatus, VmProvider};
use crate::queue_runner::{runner_spec, LABEL_REPO, ROLE_QUEUE_RUNNER};

/// How long adoption waits for a runner that builds the commit now.
const WAIT_FOR_BUILD: Duration = Duration::from_secs(10 * 60);
/// How often it reads the index meanwhile.
const POLL: Duration = Duration::from_secs(15);
/// Most bytes an adopted build may unpack to.
const MAX_BINARY: u64 = 1024 * 1024 * 1024;
/// Longest one git command may take.
const GIT_TIMEOUT: Duration = Duration::from_secs(30);

/// Adopts published builds from this install's runner.
#[derive(Clone)]
pub(super) struct Adopter {
    provider: Arc<dyn VmProvider>,
    install: String,
    wait: Duration,
    poll: Duration,
}

impl std::fmt::Debug for Adopter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Adopter")
            .field("install", &self.install)
            .finish_non_exhaustive()
    }
}

/// The source tree a cloud build would be built from.
struct Source {
    head: String,
    /// The folder, relative to the repo's top, the build is made in
    dir: String,
    /// The repository, `owner/name`
    repo: String,
}

impl Adopter {
    /// Adopts from the runner `install` labelled, through `provider`.
    pub(super) fn new(provider: Arc<dyn VmProvider>, install: String) -> Self {
        Self {
            provider,
            install,
            wait: WAIT_FOR_BUILD,
            poll: POLL,
        }
    }

    /// This adopter, waiting `wait` for a build under way, reading every
    /// `poll` (tests).
    #[cfg(test)]
    pub(super) const fn waiting(mut self, wait: Duration, poll: Duration) -> Self {
        self.wait = wait;
        self.poll = poll;
        self
    }

    /// Install the runner's build of the commit the source tree of
    /// `script` is clean at as the cloud build at `out`, with its
    /// sidecar.
    ///
    /// # Errors
    /// Why it wasn't adopted: the caller builds here instead.
    pub(super) async fn adopt(&self, script: &Path, out: &Path) -> Result<CachedBuild, String> {
        let root = script
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| format!("{} has no source tree", script.display()))?;
        let source = source(root).await?;
        let runner = self.runner(&source.repo).await?;
        let cache = cache_dir(&runner_spec(&runner.name, &source.repo));
        let record = self.record(&runner.name, &cache, &source).await?;
        let packed = self
            .read(
                &runner.name,
                &cache.join(packed_file(&record.build)),
                MAX_PACKED_DOWNLOAD,
            )
            .await?;
        let key_text = self.read(&runner.name, &cache.join(KEY_FILE), 1024).await?;
        let key = parse_key(&String::from_utf8_lossy(&key_text))
            .ok_or_else(|| "the cache's key doesn't read".to_string())?;
        let cached = CachedBuild {
            build: record.build.clone(),
            commit: record.commit.clone(),
            sha256: record.sha256.clone(),
            runner: runner.name.clone(),
            capability: capability(&key, &record.build),
        };
        let installing = (out.to_path_buf(), cached.clone());
        tokio::task::spawn_blocking(move || {
            install(&packed, &record, &installing.0, &installing.1)
        })
        .await
        .map_err(|e| e.to_string())??;
        Ok(cached)
    }

    /// This install's runner of `repo`, when it is awake.
    async fn runner(&self, repo: &str) -> Result<MachineInfo, String> {
        let selector = [
            format!("{LABEL_ROLE}={ROLE_QUEUE_RUNNER}"),
            format!("{LABEL_REPO}={}", repo_tag(repo)),
        ];
        let machines = self
            .provider
            .list(&selector)
            .await
            .map_err(|e| format!("listing the runner: {e}"))?;
        let ours = machines
            .into_iter()
            .find(|m| m.labels.get(LABEL_INSTALL) == Some(&self.install))
            .ok_or_else(|| format!("no merge queue runner for {repo}"))?;
        if ours.status != MachineStatus::Running {
            return Err(format!("the runner {} isn't awake", ours.name));
        }
        Ok(ours)
    }

    /// The record of `source`'s build in the cache at `cache` on `runner`,
    /// waiting for it while the runner builds that commit.
    async fn record(
        &self,
        runner: &str,
        cache: &Path,
        source: &Source,
    ) -> Result<BuildRecord, String> {
        let started = Instant::now();
        loop {
            let bytes = self
                .read(runner, &cache.join(INDEX_FILE), MAX_INDEX_BYTES)
                .await?;
            let index = CacheIndex::parse(&bytes);
            if let Some(record) = index.by_commit(&source.head, &source.dir) {
                return Ok(record.clone());
            }
            if !index.is_building(&source.head) || started.elapsed() >= self.wait {
                return Err(format!("the runner has no build of {}", source.head));
            }
            tracing::info!(commit = %source.head, "waiting for the runner's build of this commit");
            tokio::time::sleep(self.poll).await;
        }
    }

    /// `path` on `runner`, at most `max` bytes.
    async fn read(&self, runner: &str, path: &Path, max: u64) -> Result<Vec<u8>, String> {
        let shown = path.display().to_string();
        self.provider
            .download(runner, &shown, max)
            .await
            .map_err(|e| format!("reading {shown} on {runner}: {e}"))
    }
}

/// Check `packed`, the build `record` names, and install it at `out`
/// with `cached` as its sidecar. Blocking.
fn install(
    packed: &[u8],
    record: &BuildRecord,
    out: &Path,
    cached: &CachedBuild,
) -> Result<(), String> {
    let binary = unpack(packed, MAX_BINARY).map_err(|e| format!("unpacking: {e}"))?;
    let digest = crate::fleet::build_digest(&binary);
    if digest != record.build {
        return Err(format!("its digest is {digest}, not {}", record.build));
    }
    if sha256_hex(&binary) != record.sha256 {
        return Err("its sha256 isn't the index's".into());
    }
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("creating {}: {e}", dir.display()))?;
    }
    let tmp = PathBuf::from(format!("{}.adopt", out.display()));
    std::fs::write(&tmp, &binary).map_err(|e| format!("writing {}: {e}", tmp.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(&tmp, mode).map_err(|e| format!("chmod: {e}"))?;
    }
    let sidecar = serde_json::to_vec_pretty(cached).map_err(|e| e.to_string())?;
    // The sidecar goes first: one left over names another build, which a
    // machine never fetches for this one.
    write_replacing(&sidecar_path(out), &sidecar).map_err(|e| format!("writing sidecar: {e}"))?;
    std::fs::rename(&tmp, out).map_err(|e| format!("installing {}: {e}", out.display()))
}

/// The source tree at `root`, when it is clean, and where it is.
async fn source(root: &Path) -> Result<Source, String> {
    let changes = git(root, &["status", "--porcelain", "--", "."]).await?;
    if !changes.is_empty() {
        return Err("the source tree has uncommitted changes".into());
    }
    let head = git(root, &["rev-parse", "HEAD"]).await?;
    let prefix = git(root, &["rev-parse", "--show-prefix"]).await?;
    let slug = origin_slug(root)
        .await
        .ok_or_else(|| "the source tree's origin isn't on GitHub".to_string())?;
    Ok(Source {
        head,
        dir: prefix.trim_end_matches('/').to_string(),
        repo: slug.to_string(),
    })
}

/// `git -C dir args`'s trimmed stdout.
async fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let run = tokio::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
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

#[cfg(test)]
#[path = "adopt_tests.rs"]
mod tests;
