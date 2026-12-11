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
//! - A session still waiting for the keyring's unlock has no loop yet:
//!   [`SessionTask::finish`] ends the wait, and finishes the session the
//!   wait opened, if it opened one.

use crate::event_loop;
use crate::shutdown::Steps;
use aura_exec_tools::BackgroundProcessHook;
use std::sync::Arc;
use tokio::task::{JoinError, JoinHandle};
use tokio_util::sync::CancellationToken;
use tracing::warn;

/// The spawned agent event loop of a [`super::UiSession`], and the
/// background commands its agents started; or, while the OS keyring
/// holding the store's key is locked, the task waiting for its unlock
/// that opens them ([`super::keyring_gate`]).
pub struct SessionTask {
    state: State,
}

enum State {
    Running(Running),
    /// A client of a hub elsewhere (`crate::hub_client`): no loop here,
    /// only the link to it
    Remote {
        /// Tells the link the UI is gone
        quit: CancellationToken,
        /// The link
        link: JoinHandle<()>,
    },
    /// Waiting for the keyring's unlock, then opening the session
    Gated {
        /// Tells the wait the UI is gone
        quit: CancellationToken,
        /// The wait and the open after it; `None` when it ended unopened
        opening: JoinHandle<anyhow::Result<Option<Running>>>,
    },
}

/// The running event loop and the background commands its agents started.
pub(super) struct Running {
    pub(super) handle: JoinHandle<anyhow::Result<()>>,
    pub(super) background: Arc<dyn BackgroundProcessHook>,
    /// Tells the event loop the UI is gone, so it shuts down
    pub(super) quit: CancellationToken,
    /// Kills the background commands once `quit` is cancelled
    pub(super) stopping_background: JoinHandle<()>,
}

impl SessionTask {
    /// The task of a session that is running.
    pub(super) fn running(running: Running) -> Self {
        Self {
            state: State::Running(running),
        }
    }

    /// The task of a client of a hub elsewhere: `link` ends on `quit`.
    pub(crate) fn remote(quit: CancellationToken, link: JoinHandle<()>) -> Self {
        Self {
            state: State::Remote { quit, link },
        }
    }

    /// The task of a session waiting for the keyring's unlock: `opening`
    /// ends on `quit`, or opens the session.
    pub(super) fn gated(
        quit: CancellationToken,
        opening: JoinHandle<anyhow::Result<Option<Running>>>,
    ) -> Self {
        Self {
            state: State::Gated { quit, opening },
        }
    }

    /// Call once the UI has quit. Tells the event loop to shut down and
    /// waits for it while the background commands are killed: the loop
    /// cancels the agents' running turns and gives them time to end and
    /// save their sessions, which an aborted loop would lose. A loop
    /// still running after [`event_loop::FINISH_GRACE`] is aborted. A
    /// session still waiting for the keyring stops waiting; one it opened
    /// meanwhile finishes as above.
    ///
    /// # Errors
    ///
    /// The event loop's error, or a join error when it panicked.
    pub async fn finish(self) -> anyhow::Result<()> {
        match self.state {
            State::Running(running) => running.finish().await,
            State::Remote { quit, link } => {
                // The hub goes on: only the link here ends.
                quit.cancel();
                let _ = tokio::time::timeout(event_loop::FINISH_GRACE, link).await;
                Ok(())
            }
            State::Gated { quit, opening } => match finish_gate(quit, opening).await? {
                Some(running) => running.finish().await,
                None => Ok(()),
            },
        }
    }
}

/// Stop the keyring wait and take the session it opened, if any. A wait
/// still busy after [`event_loop::FINISH_GRACE`] (opening the session it
/// just unlocked) is aborted.
async fn finish_gate(
    quit: CancellationToken,
    mut opening: JoinHandle<anyhow::Result<Option<Running>>>,
) -> anyhow::Result<Option<Running>> {
    quit.cancel();
    match tokio::time::timeout(event_loop::FINISH_GRACE, &mut opening).await {
        Ok(Ok(opened)) => opened.map_err(|e| e.context("opening the session after the unlock")),
        Ok(Err(join_err)) if join_err.is_cancelled() => Ok(None),
        Ok(Err(join_err)) => Err(anyhow::anyhow!(
            "the task waiting for the keyring did not join cleanly: {join_err}"
        )),
        Err(_) => {
            warn!("The session opening after the keyring unlock did not stop in time; aborting it");
            opening.abort();
            Ok(None)
        }
    }
}

impl Running {
    async fn finish(mut self) -> anyhow::Result<()> {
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
