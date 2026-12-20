//! Keeping the cloud build current: the hub rebuilds the cloud build it
//! gives machines with `scripts/build-cloud-binary.sh`, from the source
//! tree it was built from, in the background: when that build is older
//! than the hub's own executable ([`CloudBuild::rebuild_if_stale`]), and
//! when a base build refused it ([`CloudBuild::rebuild`]).
//!
//! ## Invariants
//!
//! - One rebuild at a time, and one try per hub executable: a failed
//!   rebuild isn't tried again until the hub itself is rebuilt, so a
//!   broken build doesn't loop.
//! - The hub's own executable, the cloud build when no other was found,
//!   is never rebuilt over.
//! - The script installs through a temporary file and a rename, so
//!   machines never get a half-written build; the hub's next read of the
//!   build (`CloudHub::hub_build`) sees the new file by its size and
//!   time, and outdated machines are updated before their next turn.
//! - Refresh does not block provisioning. Only a local script writes
//!   a log; adoption must not direct users to a previous attempt's log.
//! - Without the script (a hub installed without its source tree, or a
//!   test) nothing runs and the old warning stays.
//! - The script runs with a time limit, killed with its process when it
//!   passes it, its output in a log file next to the build.
//! - A stale build is first adopted from the merge queue runner's build
//!   cache when the source tree is clean at a commit the runner built
//!   (`adopt.rs`, `build_cache`): the runner's build becomes the cloud
//!   build, with a sidecar (`<build>.cache.json`) machines fetch it by.
//!   Any miss builds here as before. A rebuild after a base build refused
//!   the build never adopts, so a refused cached build isn't taken again.
//!   A build made here removes the sidecar.
//! - A stale build the script already made from the source tree as it is
//!   now is not built again (`built_from`): only the hub's executable
//!   changed. A build a base build refused is rebuilt all the same.
//! - A local build is one of this computer's builds: it first takes a
//!   build slot when the app caps them (`aura_exec_tools::build_slots`),
//!   before its time limit starts.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use parking_lot::Mutex;
use tokio::sync::watch;

use aura_exec_tools::build_slots::{self, BuildSlots};

use super::adopt::Adopter;
use super::built_from;
use crate::build_cache::sidecar_path;

/// How long a rebuild may take: the release profile takes minutes, a
/// container build on a cold cache longer.
const REBUILD_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// The script, relative to the source tree's root.
pub(super) const SCRIPT: &str = "scripts/build-cloud-binary.sh";

/// Whether a cloud build last changed at `cloud` is older than the hub's
/// executable, last changed at `hub`.
#[must_use]
pub(super) fn stale(cloud: SystemTime, hub: SystemTime) -> bool {
    hub > cloud
}

/// The rebuild script of the source tree this hub was built from, when
/// that tree is still there.
#[must_use]
pub(crate) fn source_script() -> Option<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let script = root.join(SCRIPT);
    script.is_file().then_some(script)
}

/// Where a rebuild of the cloud build at `out` writes its output.
#[must_use]
pub(super) fn log_path(out: &Path) -> PathBuf {
    out.with_extension("build.log")
}

/// When the hub's executable last changed.
fn hub_modified() -> Option<SystemTime> {
    std::env::current_exe()
        .and_then(std::fs::metadata)
        .and_then(|meta| meta.modified())
        .ok()
}

/// Whether `path` is the hub's own executable (or can't be told apart
/// from it).
fn is_hub_executable(path: &Path) -> bool {
    let canonical = |path: &Path| std::fs::canonicalize(path).unwrap_or_else(|_| path.into());
    std::env::current_exe()
        .ok()
        .is_none_or(|exe| canonical(&exe) == canonical(path))
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Refresh {
    #[default]
    Idle,
    Adopting,
    Local,
}

/// The hub's rebuilds of its cloud build.
#[derive(Debug, Default)]
pub(super) struct CloudBuild {
    /// The rebuild script; `None` without the source tree, and in tests
    script: Option<PathBuf>,
    /// Whether a rebuild runs
    running: Arc<watch::Sender<Refresh>>,
    /// The hub executable's time a rebuild was last tried for
    tried_for: Arc<Mutex<Option<SystemTime>>>,
    /// Adopts a build the merge queue runner published; `None` in tests
    /// that don't ask for one
    adopter: Option<Adopter>,
}

impl CloudBuild {
    /// Rebuilds with `script`.
    pub(super) fn new(script: Option<PathBuf>) -> Self {
        Self {
            script,
            ..Self::default()
        }
    }

    /// This, adopting the runner's builds with `adopter` first when the
    /// build is stale.
    pub(super) fn adopting(mut self, adopter: Adopter) -> Self {
        self.adopter = Some(adopter);
        self
    }

    /// Whether a rebuild runs.
    pub(super) fn running(&self) -> bool {
        *self.running.borrow() != Refresh::Idle
    }

    pub(super) fn building_locally(&self) -> bool {
        *self.running.borrow() == Refresh::Local
    }

    /// Wait until no rebuild runs: at once when none does.
    #[cfg(test)]
    pub(super) async fn finished(&self) {
        let _ = self
            .running
            .subscribe()
            .wait_for(|state| *state == Refresh::Idle)
            .await;
    }

    /// Say a rebuild runs, or no longer does, as one would.
    pub(super) fn set_running(&self, running: bool) {
        self.running.send_replace(if running {
            Refresh::Adopting
        } else {
            Refresh::Idle
        });
    }

    /// Rebuild the cloud build at `path`, last changed at `modified`, in
    /// the background when it is older than the hub's executable
    /// ([`Self::rebuild`]). Returns whether one started.
    pub(super) fn rebuild_if_stale(&self, path: &Path, modified: SystemTime) -> bool {
        let Some(hub) = hub_modified() else {
            return false;
        };
        if !stale(modified, hub) {
            return false;
        }
        if self.script.is_none() {
            tracing::warn!(
                path = %path.display(),
                "the cloud build is older than this hub; rebuild it with {SCRIPT}"
            );
            return false;
        }
        self.start(path, hub, self.adopter.clone(), true)
    }

    /// Rebuild the cloud build at `path` in the background, however old
    /// it is. Returns whether one started: not without the script, while
    /// one runs, once one was tried for this hub executable, or when
    /// `path` is that executable.
    pub(super) fn rebuild(&self, path: &Path) -> bool {
        hub_modified().is_some_and(|hub| self.start(path, hub, None, false))
    }

    /// Start a rebuild for the hub executable last changed at `hub`,
    /// adopting the runner's build with `adopter` first when given. With
    /// `unless_current`, nothing is built when the build was made from
    /// the source tree as it is ([`built_from::up_to_date`]).
    fn start(
        &self,
        path: &Path,
        hub: SystemTime,
        adopter: Option<Adopter>,
        unless_current: bool,
    ) -> bool {
        let Some(script) = self.script.clone() else {
            return false;
        };
        if is_hub_executable(path) {
            return false;
        }
        if self.tried_for.lock().replace(hub) == Some(hub) {
            return false;
        }
        if !self.running.send_if_modified(|state| {
            if *state != Refresh::Idle {
                return false;
            }
            *state = if adopter.is_some() || unless_current {
                Refresh::Adopting
            } else {
                Refresh::Local
            };
            true
        }) {
            return false;
        }
        let running = Arc::clone(&self.running);
        let out = path.to_path_buf();
        tokio::spawn(async move {
            if unless_current && built_from::up_to_date(&script, &out).await {
                tracing::info!(
                    path = %out.display(),
                    "the cloud build was made from this source tree; not rebuilding it"
                );
            } else {
                refresh(&script, &out, adopter, &running).await;
            }
            running.send_replace(Refresh::Idle);
        });
        true
    }
}

/// Make the cloud build at `out` anew: adopted with `adopter` when
/// given and it can, else built here with `script`.
async fn refresh(
    script: &Path,
    out: &Path,
    adopter: Option<Adopter>,
    running: &watch::Sender<Refresh>,
) {
    if let Some(adopter) = adopter {
        if adopted(&adopter, script, out).await {
            // The runner's build is not the one the stamp names.
            let _ = tokio::fs::remove_file(built_from::stamp_path(out)).await;
            return;
        }
    }
    running.send_replace(Refresh::Local);
    match run_script(script, out, REBUILD_TIMEOUT, build_slots::enabled()).await {
        Ok(()) => {
            let _ = tokio::fs::remove_file(sidecar_path(out)).await;
            tracing::info!(
                path = %out.display(),
                "rebuilt the cloud build; machines update before their next turn"
            );
        }
        Err(why) => tracing::warn!(
            path = %out.display(),
            %why,
            "could not rebuild the cloud build; rebuild it with {SCRIPT}"
        ),
    }
}

/// Whether `adopter` installed the runner's build of the source tree of
/// `script` at `out`; why not is logged.
async fn adopted(adopter: &Adopter, script: &Path, out: &Path) -> bool {
    match adopter.adopt(script, out).await {
        Ok(cached) => {
            tracing::info!(
                path = %out.display(),
                build = %cached.build,
                commit = %cached.commit,
                runner = %cached.runner,
                "adopted the merge queue runner's cloud build; machines fetch it from the runner"
            );
            true
        }
        Err(why) => {
            tracing::info!(%why, "no cached cloud build to adopt; building it here");
            false
        }
    }
}

/// Run `script` to build and install the cloud build at `out`, within
/// `timeout`, its output in [`log_path`]. With `slots`, it first waits
/// for a build slot, holds it until the script ended and tells the
/// script so.
///
/// # Errors
/// The script couldn't start, failed, or took longer than `timeout`.
pub(super) async fn run_script(
    script: &Path,
    out: &Path,
    timeout: Duration,
    slots: Option<&BuildSlots>,
) -> Result<(), String> {
    let _slot = match slots {
        Some(slots) => Some(
            slots
                .acquire(build_slots::MAX_WAIT, tokio::time::sleep)
                .await,
        ),
        None => None,
    };
    let log_path = log_path(out);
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
    let mut command = tokio::process::Command::new("bash");
    if slots.is_some() {
        command.env(build_slots::HELD_ENV, "1");
    }
    let mut child = command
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
        let ran = run_script(&script, &out, Duration::from_secs(30), None).await;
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
        let ran = run_script(&script, &out, Duration::from_secs(30), None).await;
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
            None,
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
        let build = CloudBuild::new(Some(script.clone()));
        assert!(build.rebuild_if_stale(&out, old));
        assert!(!build.rebuild_if_stale(&out, old), "once");
        assert!(
            !build.rebuild(&out),
            "nor again when a base build refuses it"
        );
        assert!(
            !CloudBuild::default().rebuild_if_stale(&out, old),
            "no script, no run"
        );
        let fresh = SystemTime::now() + Duration::from_secs(3600);
        assert!(!CloudBuild::new(Some(script)).rebuild_if_stale(&out, fresh));
    }

    #[tokio::test]
    async fn a_refused_build_is_rebuilt_whatever_its_age_but_never_the_hub_itself() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let script = dir.path().join("build.sh");
        std::fs::write(&script, "printf new > \"$AURA_CLOUD_BINARY_OUT\"\n")
            .unwrap_or_else(|e| panic!("{e}"));
        let hub = std::env::current_exe().unwrap_or_else(|e| panic!("{e}"));
        let build = CloudBuild::new(Some(script));
        assert!(!build.rebuild(&hub), "the hub's executable");
        assert!(!build.running());

        let out = dir.path().join("aura");
        assert!(build.rebuild(&out));
        assert!(build.running());
        for _ in 0..300 {
            if !build.running() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(!build.running(), "done");
        assert_eq!(std::fs::read_to_string(&out).ok().as_deref(), Some("new"));
        assert!(!build.rebuild(&out), "once per hub executable");
    }

    #[tokio::test]
    async fn a_wait_for_the_rebuild_ends_once_its_build_is_installed() {
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let script = dir.path().join("build.sh");
        std::fs::write(
            &script,
            "sleep 0.2\nprintf new > \"$AURA_CLOUD_BINARY_OUT\"\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let build = CloudBuild::new(Some(script));
        tokio::time::timeout(Duration::from_secs(5), build.finished())
            .await
            .unwrap_or_else(|_| panic!("none runs, so no wait"));

        let out = dir.path().join("aura");
        assert!(build.rebuild(&out));
        tokio::time::timeout(Duration::from_secs(30), build.finished())
            .await
            .unwrap_or_else(|_| panic!("the rebuild ended"));
        assert!(!build.running());
        assert_eq!(std::fs::read_to_string(&out).ok().as_deref(), Some("new"));
    }
}
