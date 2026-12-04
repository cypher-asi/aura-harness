//! The session's event loop as a task, and how it ends.
//!
//! ## Invariants
//!
//! - [`SessionTask::finish`] tells the loop to quit before anything else,
//!   so its turns get every moment of their grace to end and save.
//! - The background commands' kill runs alongside the loop's shutdown
//!   and is never cut off: no command an agent started outlives the app.
//! - A loop still running after [`event_loop::FINISH_GRACE`] is aborted;
//!   what it had not saved resumes from the last checkpoint.

use crate::event_loop;
use crate::shutdown::Steps;
use aura_exec_tools::BackgroundProcessHook;
use std::sync::Arc;
use tokio::task::{JoinError, JoinHandle};
use tokio_util::sync::CancellationToken;
use tracing::warn;

/// The spawned agent event loop of a [`super::UiSession`], and the
/// background commands its agents started.
pub struct SessionTask {
    pub(super) handle: JoinHandle<anyhow::Result<()>>,
    pub(super) background: Arc<dyn BackgroundProcessHook>,
    /// Tells the event loop the UI is gone, so it shuts down
    pub(super) quit: CancellationToken,
    /// Kills the background commands once `quit` is cancelled
    pub(super) stopping_background: JoinHandle<()>,
}

impl SessionTask {
    /// Call once the UI has quit. Tells the event loop to shut down and
    /// waits for it while the background commands are killed: the loop
    /// cancels the agents' running turns and gives them time to end and
    /// save their sessions, which an aborted loop would lose. A loop
    /// still running after [`event_loop::FINISH_GRACE`] is aborted.
    ///
    /// # Errors
    ///
    /// The event loop's error, or a join error when it panicked.
    pub async fn finish(mut self) -> anyhow::Result<()> {
        let mut steps = Steps::start("session");
        self.quit.cancel();
        let grace = event_loop::FINISH_GRACE;
        let joined = tokio::time::timeout(grace, &mut self.handle).await;
        steps.mark("event loop");
        if let Err(error) = (&mut self.stopping_background).await {
            warn!(%error, "Stopping the background commands failed");
        }
        // Any a turn started while it ended.
        stop_background_now(Arc::clone(&self.background)).await;
        steps.mark("background commands");
        steps.report();
        match joined {
            Ok(joined) => loop_result(joined),
            Err(_) => {
                warn!(
                    grace_ms = u64::try_from(grace.as_millis()).unwrap_or(u64::MAX),
                    "Agent event loop did not shut down in time; aborting it"
                );
                self.handle.abort();
                Ok(())
            }
        }
    }
}

/// What the event loop's task ending with `joined` means for the process:
/// a loop that failed or panicked makes it exit non-zero, and one that was
/// aborted is not a failure.
fn loop_result(joined: Result<anyhow::Result<()>, JoinError>) -> anyhow::Result<()> {
    match joined {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(e.context("agent event loop failed")),
        Err(join_err) if join_err.is_cancelled() => Ok(()),
        Err(join_err) => Err(anyhow::anyhow!(
            "agent event loop task did not join cleanly: {join_err}"
        )),
    }
}

/// Stop the agents' background commands once `quit` is cancelled, by
/// [`SessionTask::finish`] or by a power stop, whose build check must not
/// wait on an agent's `cargo test` holding Cargo's lock.
pub(super) fn stop_background_on_quit(
    background: Arc<dyn BackgroundProcessHook>,
    quit: CancellationToken,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        quit.cancelled().await;
        stop_background_now(background).await;
    })
}

/// Kill every background command, on a blocking thread: each kill waits
/// for its process group to be reaped.
async fn stop_background_now(background: Arc<dyn BackgroundProcessHook>) {
    let killing = tokio::task::spawn_blocking(move || {
        event_loop::processes::stop_background_commands(background.as_ref());
    });
    if let Err(error) = killing.await {
        warn!(%error, "Stopping the background commands failed");
    }
}

#[cfg(test)]
mod tests;
