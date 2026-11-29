//! A cloud turn that failed because its machine's disk was full: the
//! node couldn't even record the prompt, or refused the turn
//! ([`crate::disk::DiskFull`]), so the agent never got a turn to clean up
//! itself. The hub cleans the machine's build files over
//! boxd's exec API, which needs nothing of the node's store
//! ([`CloudHub::free_build_space`]), restarts the node so its store opens
//! afresh, and runs the turn once more.
//!
//! ## Invariants
//!
//! - At most one retry per turn: [`retry_once_if_disk_full`] calls its
//!   retry once, by construction, and a turn the user stopped is never
//!   retried.
//! - Only build files under the workspace's `target/` are deleted
//!   ([`crate::disk::cleanup::cleanup_script`]); sources, git state and
//!   the node's data (`/var/lib/aura`) are never touched.
//! - Nothing freed, no retry: the turn fails as before, its chat saying
//!   why.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::follow::StreamEnd;
use super::node_client::NodeClient;
use super::turn::TurnPrompt;
use super::{CloudHub, RemoteEvent};
use crate::disk::cleanup::{cleanup_script, is_disk_full, parse_cleanup, Freed};
use crate::fleet::WorkGuard;
use crate::{CloudError, CloudResult};

/// Longest the cleanup of a machine's build files may take.
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(180);

/// One try of a turn: the node it ran on, its run once started, how it
/// ended, and the guard holding its machine awake.
pub(super) struct Tried {
    pub(super) node: NodeClient,
    pub(super) run_id: Option<String>,
    pub(super) end: StreamEnd,
    pub(super) guard: WorkGuard,
}

impl Tried {
    /// Why it failed, when it did.
    fn failure(&self) -> Option<String> {
        match &self.end {
            StreamEnd::Seen(Err(err)) => Some(err.to_string()),
            _ => None,
        }
    }
}

impl CloudHub {
    /// Delete the build files under the workspace's `target/` on `hex`'s
    /// machine, over boxd's exec API: each `target/*/incremental`, and
    /// `target/debug/deps` while the disk stays nearly full. Returns what
    /// it freed.
    ///
    /// # Errors
    ///
    /// When the agent has no machine, the exec fails, or the script's
    /// answer can't be read.
    pub async fn free_build_space(&self, hex: &str) -> CloudResult<Freed> {
        let view = self.fleet.view(hex).ok_or_else(|| CloudError::NotFound {
            what: "machine",
            name: hex.to_string(),
        })?;
        let machine = view.machine.name;
        let script = cleanup_script(None).ok_or_else(|| CloudError::BadState {
            machine: machine.clone(),
            state: "no workspace".into(),
            op: "clean its build files",
        })?;
        let out = self
            .fleet
            .provider()
            .exec(&machine, &script, None, CLEANUP_TIMEOUT)
            .await?;
        if !out.success() {
            return Err(CloudError::ExecFailed {
                machine,
                command: "clean build files".into(),
                exit_code: out.exit_code,
                stderr: out.stderr_summary(400),
            });
        }
        let freed =
            parse_cleanup(&out.stdout_text()).ok_or_else(|| CloudError::InvalidResponse {
                op: "clean build files",
                message: out.stdout_text(),
            })?;
        tracing::info!(agent = %hex, %machine, freed = freed.freed, "cleaned a full machine's build files");
        Ok(freed)
    }

    /// `tried`, or when it failed on a full disk, the turn run once more
    /// after the machine's build files were cleaned and its node
    /// restarted. A stopped turn is never retried.
    pub(super) async fn retry_if_disk_full(
        self: &Arc<Self>,
        tried: Tried,
        turn: &TurnPrompt,
        tx: &mpsc::Sender<RemoteEvent>,
        cancel: &CancellationToken,
    ) -> Tried {
        if cancel.is_cancelled() {
            return tried;
        }
        let hex = turn.agent.to_hex();
        retry_once_if_disk_full(
            tried,
            Tried::failure,
            || self.free_build_space(&hex),
            |failed| self.try_again(failed, turn, tx, cancel),
            tx,
        )
        .await
    }

    /// Run `turn` again after `failed`, which never wrote the turn (its
    /// prompt couldn't be recorded): let its run go, restart the node so
    /// its store opens afresh, and drive the turn on it.
    async fn try_again(
        self: &Arc<Self>,
        failed: Tried,
        turn: &TurnPrompt,
        tx: &mpsc::Sender<RemoteEvent>,
        cancel: &CancellationToken,
    ) -> Tried {
        let hex = turn.agent.to_hex();
        if let Some(run_id) = failed.run_id.as_deref() {
            self.end_turn_mark(turn.agent, run_id);
        }
        self.saw_run_end(&hex);
        let Tried { node, guard, .. } = failed;
        drop(guard);
        let woken = match self.fleet.restart_node(&hex).await {
            Ok(()) => self.wake_for_turn(&hex, tx).await,
            Err(err) => Err(err),
        };
        let guard = self.fleet.begin_work(&hex);
        match woken {
            Ok(node) => {
                let (node, run_id, end) = self.drive_reaching(node, turn, tx, cancel).await;
                Tried {
                    node,
                    run_id,
                    end,
                    guard,
                }
            }
            Err(err) => Tried {
                node,
                run_id: None,
                end: StreamEnd::Seen(Err(err)),
                guard,
            },
        }
    }
}

/// `first`, or when `failure` says it failed on a full disk and `free`
/// made room, what `again` makes of it, which is called once at most.
/// Each way is said on `tx`.
pub(super) async fn retry_once_if_disk_full<T, Freeing, Again>(
    first: T,
    failure: impl Fn(&T) -> Option<String>,
    free: impl FnOnce() -> Freeing,
    again: impl FnOnce(T) -> Again,
    tx: &mpsc::Sender<RemoteEvent>,
) -> T
where
    Freeing: Future<Output = CloudResult<Freed>>,
    Again: Future<Output = T>,
{
    let Some(why) = failure(&first).filter(|why| is_disk_full(why)) else {
        return first;
    };
    tracing::warn!(%why, "a cloud turn failed on a full disk; cleaning its build files");
    let note = match free().await {
        Ok(freed) if freed.freed > 0 => {
            let note = format!(
                "Its machine's disk was full. {} Retrying the turn once.",
                freed.note()
            );
            let _ = tx.send(RemoteEvent::Warning(note)).await;
            return again(first).await;
        }
        Ok(_) => "Its machine's disk is full, and no build files under target/ were left to \
                  free. Free space on it, or move the agent to a new machine (/local, then \
                  /cloud)."
            .to_string(),
        Err(err) => {
            format!("Its machine's disk is full, and its build files couldn't be cleaned: {err}")
        }
    };
    let _ = tx.send(RemoteEvent::Warning(note)).await;
    first
}
