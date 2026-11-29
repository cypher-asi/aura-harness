//! Keeping the cloud build current: when the hub's own executable is
//! newer than the cloud build it gives machines, the hub rebuilds that
//! build with `scripts/build-cloud-binary.sh` from the source tree it was
//! built from, in the background ([`CloudBuild::rebuild_if_stale`]).
//!
//! ## Invariants
//!
//! - One rebuild at a time, and one try per hub executable: a failed
//!   rebuild isn't tried again until the hub itself is rebuilt, so a
//!   broken build doesn't loop.
//! - The script installs through a temporary file and a rename, so
//!   machines never get a half-written build; the hub's next read of the
//!   build (`CloudHub::hub_build`) sees the new file by its size and
//!   time, and outdated machines are updated before their next turn.
//! - Without the script (a hub installed without its source tree) nothing
//!   runs and the old warning stays.
//! - The script runs with a time limit, killed with its process when it
//!   passes it, its output in a log file next to the build.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use parking_lot::Mutex;

/// How long a rebuild may take: the release profile takes minutes, a
/// container build on a cold cache longer.
const REBUILD_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// The script, relative to the source tree's root.
const SCRIPT: &str = "scripts/build-cloud-binary.sh";

/// Whether a cloud build last changed at `cloud` is older than the hub's
/// executable, last changed at `hub`.
#[must_use]
pub(super) fn stale(cloud: SystemTime, hub: SystemTime) -> bool {
    hub > cloud
}

/// The rebuild script of the source tree this hub was built from, when
/// that tree is still there.
#[must_use]
pub(super) fn source_script() -> Option<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let script = root.join(SCRIPT);
    script.is_file().then_some(script)
}

/// The hub's rebuilds of its cloud build.
#[derive(Debug, Default)]
pub(super) struct CloudBuild {
    running: Arc<AtomicBool>,
    /// The hub executable's time a rebuild was last tried for
    tried_for: Arc<Mutex<Option<SystemTime>>>,
}

impl CloudBuild {
    /// Rebuild the cloud build at `path`, last changed at `modified`,
    /// with `script` in the background when it is older than the hub's
    /// executable and no rebuild ran for this executable yet. Returns
    /// whether one started.
    pub(super) fn rebuild_if_stale(
        &self,
        script: Option<PathBuf>,
        path: &Path,
        modified: SystemTime,
    ) -> bool {
        let hub = std::env::current_exe()
            .and_then(std::fs::metadata)
            .and_then(|meta| meta.modified());
        let Ok(hub) = hub else {
            return false;
        };
        if !stale(modified, hub) {
            return false;
        }
        let Some(script) = script else {
            tracing::warn!(
                path = %path.display(),
                "the cloud build is older than this hub; rebuild it with {SCRIPT}"
            );
            return false;
        };
        if self.tried_for.lock().replace(hub) == Some(hub) {
            return false;
        }
        if self.running.swap(true, Ordering::SeqCst) {
            return false;
        }
        let running = Arc::clone(&self.running);
        let out = path.to_path_buf();
        tokio::spawn(async move {
            match run_script(&script, &out, REBUILD_TIMEOUT).await {
                Ok(()) => tracing::info!(
                    path = %out.display(),
                    "rebuilt the cloud build; machines update before their next turn"
                ),
                Err(why) => tracing::warn!(
                    path = %out.display(),
                    %why,
                    "could not rebuild the cloud build; rebuild it with {SCRIPT}"
                ),
            }
            running.store(false, Ordering::SeqCst);
        });
        true
    }
}

/// Run `script` to build and install the cloud build at `out`, within
/// `timeout`, its output in `<out>.build.log`.
///
/// # Errors
/// The script couldn't start, failed, or took longer than `timeout`.
pub(super) async fn run_script(script: &Path, out: &Path, timeout: Duration) -> Result<(), String> {
    let log_path = out.with_extension("build.log");
    if let Some(dir) = log_path.parent() {
        tokio::fs::create_dir_all(dir)
            .await
            .map_err(|e| format!("creating {}: {e}", dir.display()))?;
    }
    let log = std::fs::File::create(&log_path)
        .map_err(|e| format!("creating {}: {e}", log_path.display()))?;
    let err_log = log
        .try_clone()
        .map_err(|e| format!("opening {}: {e}", log_path.display()))?;
    tracing::info!(script = %script.display(), log = %log_path.display(), "rebuilding the cloud build");
    let mut child = tokio::process::Command::new("bash")
        .arg(script)
        .env("AURA_CLOUD_BINARY_OUT", out)
        .stdin(std::process::Stdio::null())
        .stdout(log)
        .stderr(err_log)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("running {}: {e}", script.display()))?;
    let status = tokio::time::timeout(timeout, child.wait())
        .await
        .map_err(|_| format!("took longer than {} minutes", timeout.as_secs() / 60))?
        .map_err(|e| format!("waiting for {}: {e}", script.display()))?;
    if status.success() {
        return Ok(());
    }
    let tail = std::fs::read_to_string(&log_path).unwrap_or_default();
    let tail: Vec<&str> = tail.lines().rev().take(5).collect();
    let tail: Vec<&str> = tail.into_iter().rev().collect();
    Err(format!(
        "{status}; see {}: {}",
        log_path.display(),
        tail.join(" | ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cloud_build_older_than_the_hub_is_stale() {
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(100);
        let later = then + Duration::from_secs(1);
        assert!(stale(then, later));
        assert!(!stale(later, then));
        assert!(!stale(then, then));
    }

    #[test]
    fn the_hubs_own_source_tree_has_the_script() {
        let script = source_script();
        assert!(script.is_some_and(|s| s.ends_with(SCRIPT)));
    }

    #[tokio::test]
    async fn the_script_installs_to_the_path_it_is_given() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let script = dir.path().join("build.sh");
        std::fs::write(&script, "printf new > \"$AURA_CLOUD_BINARY_OUT\"\n")
            .unwrap_or_else(|e| panic!("{e}"));
        let out = dir.path().join("bin/aura");
        let ran = run_script(&script, &out, Duration::from_secs(30)).await;
        assert_eq!(ran, Ok(()));
        assert_eq!(std::fs::read_to_string(&out).ok().as_deref(), Some("new"));
    }

    #[tokio::test]
    async fn a_failed_script_says_why_with_its_last_lines() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let script = dir.path().join("build.sh");
        std::fs::write(&script, "echo 'error: linker failed'\nexit 3\n")
            .unwrap_or_else(|e| panic!("{e}"));
        let out = dir.path().join("aura");
        let ran = run_script(&script, &out, Duration::from_secs(30)).await;
        assert!(
            ran.as_ref().is_err_and(|why| why.contains("linker failed")),
            "{ran:?}"
        );
        assert!(!out.exists());
    }

    #[tokio::test]
    async fn a_script_past_its_limit_is_stopped() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let script = dir.path().join("build.sh");
        std::fs::write(&script, "sleep 30\n").unwrap_or_else(|e| panic!("{e}"));
        let ran = run_script(
            &script,
            &dir.path().join("aura"),
            Duration::from_millis(200),
        )
        .await;
        assert!(ran.is_err_and(|why| why.contains("longer than")));
    }

    #[tokio::test]
    async fn a_stale_build_is_rebuilt_once_per_hub_executable() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let script = dir.path().join("build.sh");
        std::fs::write(&script, "printf new > \"$AURA_CLOUD_BINARY_OUT\"\n")
            .unwrap_or_else(|e| panic!("{e}"));
        let out = dir.path().join("aura");
        let old = SystemTime::UNIX_EPOCH;
        let build = CloudBuild::default();
        assert!(build.rebuild_if_stale(Some(script.clone()), &out, old));
        assert!(
            !build.rebuild_if_stale(Some(script.clone()), &out, old),
            "once"
        );
        assert!(
            !build.rebuild_if_stale(None, &out, old),
            "no script, no run"
        );
        let fresh = SystemTime::now() + Duration::from_secs(3600);
        assert!(!CloudBuild::default().rebuild_if_stale(Some(script), &out, fresh));
    }
}
