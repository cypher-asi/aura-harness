//! The project's own setup of this machine: [`SETUP_SCRIPT`], run once
//! after the hub seeded the workspace, and `GET /v1/workspace/setup`,
//! which answers how it went.
//!
//! # Invariants
//!
//! - The script runs at most once per machine. Its outcome is kept in
//!   the node's data folder ([`KEPT_NAME`]), outside the workspace an
//!   agent writes, and a node that restarts answers from it instead of
//!   running the script again. A run a restart cut off reads as failed.
//! - It is the script of the commit the hub seeded, started before any
//!   agent ran here, with the variables an agent's commands get
//!   ([`aura_exec_tools::child_env`]) and not the node's whole
//!   environment.
//! - It runs within [`SETUP_LIMIT`], silent for at most
//!   [`SETUP_SILENCE`]; its process group is killed when it ends.
//! - Nothing here waits for it to end, and its failure fails nothing:
//!   the seed is acknowledged once the script was started.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use aura_engine_cloud::workspace_setup::{
    SetupState, WorkspaceSetup, SETUP_LOG_TAIL, SETUP_SCRIPT,
};
use aura_exec_merge_queue::{run_check_on, CheckLimits};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

use super::{not_cloud, ApiResult, Json, Mutex, RouterState, State};

/// Longest the script may run: packages, a toolchain and the project's
/// crates downloaded on a small machine take a few minutes.
const SETUP_LIMIT: Duration = Duration::from_secs(20 * 60);
/// Longest the script may print nothing.
const SETUP_SILENCE: Duration = Duration::from_secs(5 * 60);
/// The setup's outcome, in the node's data folder.
const KEPT_NAME: &str = "cloud-setup.json";
/// The script's output, in the node's data folder.
const LOG_NAME: &str = "cloud-setup.log";

/// This machine's setup: whether it was started, and how it stands.
#[derive(Default)]
pub(in crate::gateway) struct SetupSlot {
    /// Set by the first start; no second one runs.
    started: AtomicBool,
    /// The run of this process, once its script was started.
    setup: Mutex<Option<WorkspaceSetup>>,
}

impl SetupSlot {
    /// Start the setup of the seeded `workspace`, keeping its outcome
    /// in `data`. Returns once the script runs, or there is none to run:
    /// the project has no script, or an outcome is kept already. Only
    /// the first call does anything.
    pub(super) async fn start(self: &Arc<Self>, workspace: PathBuf, data: PathBuf) {
        if self.started.swap(true, Ordering::SeqCst) || kept(&data).await.is_some() {
            return;
        }
        let script = workspace.join(SETUP_SCRIPT);
        if !tokio::fs::metadata(&script)
            .await
            .is_ok_and(|found| found.is_file())
        {
            return;
        }
        let running = WorkspaceSetup {
            state: SetupState::Running,
            ..WorkspaceSetup::default()
        };
        keep(&data, &running).await;
        *self.setup.lock() = Some(running);
        let slot = Arc::clone(self);
        tokio::spawn(async move {
            let ended = run(&workspace, &data).await;
            keep(&data, &ended).await;
            *slot.setup.lock() = Some(ended);
        });
    }

    /// How the setup stands, with the end of its output.
    async fn answer(&self, data: &Path) -> WorkspaceSetup {
        let live = self.setup.lock().clone();
        let mut setup = match live {
            Some(setup) => setup,
            None => kept(data).await.map(cut_off).unwrap_or_default(),
        };
        if setup.state != SetupState::None {
            setup.log = log_tail(&data.join(LOG_NAME)).await;
        }
        setup
    }
}

/// A kept setup no run of this process stands behind: one still marked
/// running was cut off by the node's restart.
fn cut_off(kept: WorkspaceSetup) -> WorkspaceSetup {
    if kept.state != SetupState::Running {
        return kept;
    }
    WorkspaceSetup {
        state: SetupState::Failed,
        reason: Some("the node restarted while the setup ran".to_string()),
        ..kept
    }
}

/// The script as a command: started with the variables an agent's
/// commands inherit, each passed by name, and nothing else.
fn command() -> String {
    let is_plain = |name: &String| {
        !name.starts_with(|first: char| first.is_ascii_digit())
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    let inherited: Vec<String> = aura_exec_tools::child_env::inherited()
        .into_iter()
        .filter_map(|(name, _)| name.into_string().ok())
        .filter(is_plain)
        .map(|name| format!("{name}=\"${name}\""))
        .collect();
    format!("exec env -i {} bash {SETUP_SCRIPT}", inherited.join(" "))
}

/// Run the script at the top of `workspace`; how it ended.
async fn run(workspace: &Path, data: &Path) -> WorkspaceSetup {
    let limits = CheckLimits {
        total: SETUP_LIMIT,
        silence: SETUP_SILENCE,
    };
    let started = Instant::now();
    tracing::info!(script = SETUP_SCRIPT, "Running the project's machine setup");
    let ran = run_check_on(workspace, &command(), limits, &data.join(LOG_NAME), &[]).await;
    let secs = started.elapsed().as_secs();
    match ran {
        Ok(()) => {
            tracing::info!(secs, "The project's machine setup is done");
            WorkspaceSetup {
                state: SetupState::Done,
                secs,
                ..WorkspaceSetup::default()
            }
        }
        Err(failure) => {
            let reason = failure.reason.lines().next().unwrap_or_default();
            tracing::warn!(secs, %reason, "The project's machine setup failed");
            WorkspaceSetup {
                state: SetupState::Failed,
                secs,
                reason: Some(reason.to_string()),
                ..WorkspaceSetup::default()
            }
        }
    }
}

/// The setup kept in `data`, when there is one.
async fn kept(data: &Path) -> Option<WorkspaceSetup> {
    let bytes = tokio::fs::read(data.join(KEPT_NAME)).await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Keep `setup` in `data`. A failure is logged and no more: the script
/// would then run again on a machine that is seeded a second time, which
/// it must bear anyway.
async fn keep(data: &Path, setup: &WorkspaceSetup) {
    let path = data.join(KEPT_NAME);
    let written = match serde_json::to_vec(setup) {
        Ok(json) => tokio::fs::write(&path, json).await,
        Err(err) => Err(std::io::Error::other(err)),
    };
    if let Err(err) = written {
        tracing::warn!(path = %path.display(), error = %err, "Could not keep the setup's outcome");
    }
}

/// The last [`SETUP_LOG_TAIL`] bytes of the script's output at `path`.
async fn log_tail(path: &Path) -> String {
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return String::new();
    };
    let size = file.metadata().await.map_or(0, |found| found.len());
    let from = size.saturating_sub(SETUP_LOG_TAIL);
    if file.seek(std::io::SeekFrom::Start(from)).await.is_err() {
        return String::new();
    }
    let mut bytes = Vec::new();
    // What could be read is what is shown; a log that can't be is empty.
    let _ = file.take(SETUP_LOG_TAIL).read_to_end(&mut bytes).await;
    String::from_utf8_lossy(&bytes).into_owned()
}

/// `GET /v1/workspace/setup`: how this machine's setup stands.
pub(in crate::gateway) async fn workspace_setup_handler(
    State(state): State<RouterState>,
) -> ApiResult<Json<WorkspaceSetup>> {
    if !state.cloud.enabled() {
        return Err(not_cloud());
    }
    Ok(Json(state.setup.answer(&state.config.data_dir).await))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_starts_with_an_agents_variables_passed_by_name() {
        let command = command();
        assert!(command.starts_with("exec env -i "), "{command}");
        assert!(command.ends_with(" bash .aura/cloud-setup.sh"), "{command}");
        assert!(command.contains(" PATH=\"$PATH\" "), "{command}");
        let passed = command.split(' ').filter(|word| word.contains('='));
        for word in passed {
            let name = word.split('=').next().unwrap_or_default();
            assert_eq!(word, format!("{name}=\"${name}\""), "{command}");
        }
    }
}
