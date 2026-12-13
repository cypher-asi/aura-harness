//! Putting the hub's build on a machine from the merge queue runner's
//! build cache (`build_cache`) instead of uploading it from this
//! computer, and falling back to the upload whenever that can't be done.
//!
//! The hub's cloud build was adopted from the cache when a sidecar sits
//! next to it (`snapshots/adopt.rs`): the build's id, sha256, the runner
//! holding it and the capability that opens it. The machine then runs
//! the fetch command (`build_cache::fetch`), which downloads the build
//! from the runner's node, unpacks it where an upload would leave it and
//! checks its sha256 against the one computed here from the hub's own
//! bytes.
//!
//! Without an adopted build, the hub pushes its build once into an awake
//! runner's cache (`build_push.rs`) and the
//! machine fetches that, with the same checks; the boot fact then says
//! `runner cache (pushed)`.
//!
//! ## Invariants
//!
//! - A fetch never fails a boot: every miss or error (no sidecar, a
//!   sidecar for another build, the runner asleep or gone, a 404, a
//!   failed download, a hash mismatch) is shown on the boot and the
//!   build is uploaded as before ([`VmFleet::fetch_cached`]).
//! - A fetched build is left staged only when its sha256 is the hub's,
//!   so a machine never runs a build other than the hub's; the install
//!   steps after it are the upload's, unchanged.
//! - The capability reaches the machine only on the fetch command's
//!   stdin.
//! - The fetch is bounded: [`FETCH_TIMEOUT`] for the whole command.

use std::path::PathBuf;
use std::time::Duration;

use parking_lot::Mutex;

use super::VmFleet;
use crate::boot::{BootReporter, BootStage};
use crate::build_cache::fetch::{fetch_script, fetch_stdin, outcome};
use crate::build_cache::{sha256_hex, CachedBuild};
use crate::provider::MachineStatus;

/// Longest the fetch command may run on the machine.
pub(super) const FETCH_TIMEOUT: Duration = Duration::from_secs(90);
/// The boot fact naming where the machine's build came from.
pub const BUILD_SOURCE_FACT: &str = "build source";

/// Where the fleet finds the cached build's sidecar, and the sha256 of
/// the build staged last.
#[derive(Debug, Default)]
pub(super) struct CachedBuilds {
    sidecar: Mutex<Option<PathBuf>>,
    /// The digest and sha256 of the last build hashed
    sha256: Mutex<Option<(String, String)>>,
}

impl VmFleet {
    /// Look for the sidecar of an adopted cloud build at `path` before
    /// each upload of the hub's build.
    pub fn set_build_sidecar(&self, path: PathBuf) {
        *self.cached_builds.sidecar.lock() = Some(path);
    }

    /// Whether `binary`, the hub's build with digest `digest`, is now
    /// staged on `machine`, fetched from a runner's build cache: the one
    /// the hub adopted it from, else one it pushed it to once
    /// (`build_push.rs`). Why not is shown on `boot` under `stage`, and
    /// the caller uploads it.
    pub(super) async fn fetch_cached(
        &self,
        machine: &str,
        (binary, digest): (&[u8], &str),
        stage: BootStage,
        boot: &BootReporter,
    ) -> bool {
        let sha256 = match self.sha256_of(binary, digest).await {
            Ok(sha256) => sha256,
            Err(why) => return Self::uploading(machine, digest, &why, stage, boot),
        };
        let adopted = match self.cached_build().await {
            Some(cached) if cached.build == digest => self
                .try_fetch(machine, &cached, &sha256, stage, boot)
                .await
                .map(|holder| (holder, cached.source)),
            Some(_) => Err(format!("no cached build of {digest}")),
            None => Err("no cached build".to_string()),
        };
        let why = match adopted {
            Ok((holder, source)) => {
                let source = source.as_deref().unwrap_or("runner cache");
                Self::fetched(digest, &holder, source, stage, boot);
                return true;
            }
            Err(why) => why,
        };
        boot.log(stage, false, why);
        match self
            .fetch_pushed(machine, (binary, digest, &sha256), stage, boot)
            .await
        {
            Ok(runner) => {
                Self::fetched(digest, &runner, "runner cache (pushed)", stage, boot);
                true
            }
            Err(why) => Self::uploading(machine, digest, &why, stage, boot),
        }
    }

    /// Fetch the build pushed once to a runner's cache, pushing it first
    /// when it wasn't; the runner it came from, or why it didn't.
    async fn fetch_pushed(
        &self,
        machine: &str,
        (binary, digest, sha256): (&[u8], &str, &str),
        stage: BootStage,
        boot: &BootReporter,
    ) -> Result<String, String> {
        let cached = self
            .push_build(machine, (binary, digest, sha256), stage, boot)
            .await?;
        let fetched = self.try_fetch(machine, &cached, sha256, stage, boot).await;
        if fetched.is_err() {
            self.push_failed(digest);
        }
        fetched
    }

    /// Show that `machine` got build `digest` from `source` on `runner`.
    fn fetched(digest: &str, runner: &str, source: &str, stage: BootStage, boot: &BootReporter) {
        boot.log(
            stage,
            false,
            format!("fetched aura {digest} from the build cache on {runner}"),
        );
        boot.fact(BUILD_SOURCE_FACT, source);
    }

    /// Show why `machine` gets build `digest` uploaded; always `false`.
    fn uploading(
        machine: &str,
        digest: &str,
        why: &str,
        stage: BootStage,
        boot: &BootReporter,
    ) -> bool {
        tracing::info!(%machine, %digest, %why, "no cached build for the machine; uploading it");
        boot.log(stage, false, format!("{why}; uploading aura {digest}"));
        boot.fact(BUILD_SOURCE_FACT, "upload");
        false
    }

    /// Fetch `cached` to `machine`, checked against `sha256`, the hub's
    /// own build's; the runner it came from, or why it didn't.
    async fn try_fetch(
        &self,
        machine: &str,
        cached: &CachedBuild,
        sha256: &str,
        stage: BootStage,
        boot: &BootReporter,
    ) -> Result<String, String> {
        let runner = self
            .provider
            .get(&cached.runner)
            .await
            .map_err(|err| format!("fetch failed: {err}"))?
            .ok_or_else(|| format!("runner {} is gone", cached.runner))?;
        if runner.status != MachineStatus::Running {
            return Err(format!("runner {} asleep", runner.name));
        }
        if sha256 != cached.sha256 {
            return Err("hash mismatch: the cached build isn't the hub's".into());
        }
        let digest = &cached.build;
        let script = fetch_script(&runner.url(), digest, sha256)
            .ok_or_else(|| format!("runner {} has no usable address", runner.name))?;
        let fetch = self.provider.exec(
            machine,
            &script,
            Some(fetch_stdin(&cached.capability)),
            FETCH_TIMEOUT,
        );
        let what = format!(
            "fetching aura {digest} from the build cache on {}",
            runner.name
        );
        let out = boot
            .wait(stage, what, Some(FETCH_TIMEOUT), fetch)
            .await
            .map_err(|err| format!("fetch failed: {err}"))?;
        let stderr = String::from_utf8_lossy(&out.stderr);
        outcome(out.exit_code, &out.stdout_text(), &stderr).map_err(|miss| miss.to_string())?;
        Ok(runner.name)
    }

    /// The record machines fetch `binary`, the hub's cloud build with
    /// digest `digest`, by: the adopted build's when it names this build,
    /// else the one pushed once, else pushed once now to an awake runner.
    /// The cloud hub's own machine fetches its build by it too, so it
    /// runs the same build as the members.
    ///
    /// # Errors
    /// Why there is none: no adopted or pushed build, and the push
    /// couldn't be made (machines then get the build by upload, which a
    /// cloud hub can't).
    pub async fn build_source(
        &self,
        (binary, digest): (&[u8], &str),
    ) -> Result<CachedBuild, String> {
        let sha256 = self.sha256_of(binary, digest).await?;
        if let Some(adopted) = self
            .cached_build()
            .await
            .filter(|cached| cached.build == digest && cached.sha256 == sha256)
        {
            return Ok(adopted);
        }
        if let Some(pushed) = self.pushed_build(digest) {
            return Ok(pushed);
        }
        let boot = BootReporter::none();
        self.push_build("", (binary, digest, &sha256), BootStage::UploadBuild, &boot)
            .await
            .map_err(|why| {
                format!("aura {digest} isn't held by a build provider or runner ({why})")
            })
    }

    /// The adopted build's sidecar, when the hub has one that reads.
    async fn cached_build(&self) -> Option<CachedBuild> {
        let path = self.cached_builds.sidecar.lock().clone()?;
        let bytes = tokio::fs::read(&path).await.ok()?;
        serde_json::from_slice(&bytes)
            .map_err(|err| tracing::warn!(path = %path.display(), error = %err, "the cached build's sidecar doesn't read"))
            .ok()
    }

    /// The sha256 of `binary`, whose digest is `digest`: hashed once per
    /// build.
    async fn sha256_of(&self, binary: &[u8], digest: &str) -> Result<String, String> {
        if let Some((_, sha256)) = self
            .cached_builds
            .sha256
            .lock()
            .as_ref()
            .filter(|(hashed, _)| hashed == digest)
        {
            return Ok(sha256.clone());
        }
        let owned = binary.to_vec();
        let sha256 = tokio::task::spawn_blocking(move || sha256_hex(&owned))
            .await
            .map_err(|err| format!("hashing the build: {err}"))?;
        *self.cached_builds.sha256.lock() = Some((digest.to_string(), sha256.clone()));
        Ok(sha256)
    }
}
