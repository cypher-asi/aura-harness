//! Starting, when the node starts, the merge queue runner it hosted
//! before (`docs/merge-queue-roadmap.md`, work item 4): a runner machine
//! that rebooted, crashed or woke lands again with no help from its hub.
//!
//! ## Invariants
//!
//! - The node's runner slot is taken before the router serves, so a hub
//!   start that comes in meanwhile waits for this one and is answered
//!   with the runner it made; there is never a second runner.
//! - Only a kept spec starts a runner: one a hub started and didn't
//!   release ([`super::queue`]). A released runner stays stopped.
//! - A start that fails is tried again a few times, the slot let go in
//!   between; it stops as soon as a runner is there (the hub's).
//!
//! The runner lands only under the repo's lease, so one that comes back
//! while another queue holds it waits for it as any start does.

use super::queue::{host, saved_spec_path, start_runner};
use super::*;
use aura_exec_merge_queue::runner::{QueueRunner, RunnerSpec};
use tokio::sync::OwnedMutexGuard;

/// How many times a start at boot is tried.
const BOOT_TRIES: u32 = 5;
/// How long between them.
const BOOT_RETRY: Duration = Duration::from_secs(30);

type Slot = Arc<tokio::sync::Mutex<Option<Arc<QueueRunner>>>>;
type HeldSlot = OwnedMutexGuard<Option<Arc<QueueRunner>>>;

/// Start the runner this node kept the spec of, if it kept one, in the
/// background; the task doing it. `None` off the cloud, or when the slot
/// is taken already (the node starts it only before it serves).
pub(in crate::gateway) fn resume_saved_runner(
    state: &RouterState,
) -> Option<tokio::task::JoinHandle<()>> {
    if !state.cloud.enabled() || !state.managed_runner.is_ordinary() {
        return None;
    }
    let slot: Slot = Arc::clone(&state.queue);
    let Ok(held) = Arc::clone(&slot).try_lock_owned() else {
        tracing::warn!("The merge queue runner's slot is taken; its kept spec isn't started");
        return None;
    };
    let path = saved_spec_path(state);
    Some(tokio::spawn(resume(slot, held, path)))
}

async fn resume(slot: Slot, mut held: HeldSlot, path: std::path::PathBuf) {
    let spec = match RunnerSpec::load(&path).await {
        Ok(Some(spec)) => spec,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!(%error, "The kept merge queue runner spec can't be read; the runner waits for its hub");
            return;
        }
    };
    let repo = spec.repo.display().to_string();
    tracing::info!(%repo, owner = %spec.owner, "Starting the merge queue runner this node ran before it stopped");
    for attempt in 1..=BOOT_TRIES {
        if held.is_some() {
            return;
        }
        match start_runner(spec.clone()).await {
            Ok(started) => {
                host(&mut held, started).await;
                return;
            }
            Err(error) => {
                tracing::warn!(%repo, attempt, of = BOOT_TRIES, %error, "The merge queue runner didn't start at boot");
            }
        }
        if attempt < BOOT_TRIES {
            drop(held);
            tokio::time::sleep(BOOT_RETRY).await;
            held = Arc::clone(&slot).lock_owned().await;
            if RunnerSpec::load(&path).await.ok().flatten().as_ref() != Some(&spec) {
                return;
            }
        }
    }
    tracing::error!(%repo, "The merge queue runner couldn't start at boot; it waits for its hub");
}
