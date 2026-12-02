//! The power menu's Shut down and Restart, on the loop's side: stop all
//! work at a safe point while telling the UI how it goes, then check the
//! build ([`crate::power`]) and say how that went.
//!
//! ## Order
//!
//! 1. The loop stops taking events; the saved inbox and queues are
//!    flushed (as on any quit), so the next start resumes them.
//! 2. The session's quit token is cancelled: the merge queues, factory
//!    scans and local git stop, each at its own safe point (a merge cut
//!    short is recovered by the next processor), and the session's
//!    watcher stops the agents' background commands.
//! 3. Every turn is cancelled and given [`POWER_GRACE`] to end. A cancel
//!    lets file writes already in flight finish and pairs every tool
//!    call with a result, so each turn saves a whole session, and a turn
//!    cut short resumes on the next start. `Stopping { running }` goes
//!    to the UI as each ends.
//! 4. The loop saves the Processes tab and closes the traces.
//! 5. `Checking`, the build check (skipped outside a source checkout),
//!    then `Stopped`. The UI decides what follows: quit, restart, or ask.

use super::lifecycle::shut_down_within;
use super::turns::WorkDone;
use super::LoopState;
use aura_ui::events::{BuildCheck, PowerProgress, PowerStop, StopStage};
use aura_ui::UiCommand;
use std::future::Future;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::info;

/// How long a power stop waits for cancelled turns to end and save. Longer
/// than a plain quit's: the window stays open and shows them ending.
pub(super) const POWER_GRACE: Duration = Duration::from_secs(15);

/// How the event loop ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LoopEnd {
    /// The UI quit or went away
    Quit,
    /// The user picked Shut down or Restart
    Power(PowerStop),
}

/// Steps 2 and 3: tell the session's services to quit, cancel every turn
/// and wait for them, reporting each that ends. Returns how many had not
/// ended when the grace ran out.
pub(super) async fn stop_work(
    state: &mut LoopState<'_>,
    done_rx: &mut mpsc::Receiver<WorkDone>,
    quit: &CancellationToken,
    stop: PowerStop,
) -> usize {
    info!(?stop, "Power stop: stopping all work");
    quit.cancel();
    shut_down_within(state, done_rx, POWER_GRACE, Some(stop)).await
}

/// Step 5: run `build` (its command as shown, and the check), unless
/// there is none to run, and tell the UI the stop is over.
pub(super) async fn check_build<F>(
    commands: &mpsc::Sender<UiCommand>,
    stop: PowerStop,
    unfinished: usize,
    build: Option<(String, F)>,
) -> BuildCheck
where
    F: Future<Output = BuildCheck>,
{
    let send = |stage| UiCommand::PowerProgress(PowerProgress { stop, stage });
    let check = match build {
        None => BuildCheck::Skipped,
        Some((command, run)) => {
            info!(%command, "Power stop: checking the build");
            let _ = commands.send(send(StopStage::Checking { command })).await;
            run.await
        }
    };
    info!(?check, unfinished, "Power stop: done");
    let stopped = StopStage::Stopped {
        unfinished,
        check: check.clone(),
    };
    let _ = commands.send(send(stopped)).await;
    check
}

/// The build check of the app as it runs now, with its command as shown;
/// `None` outside a source checkout.
pub(super) async fn current_build() -> Option<(String, impl Future<Output = BuildCheck>)> {
    // Reads a manifest or two from disk.
    let build = tokio::task::spawn_blocking(crate::power::current_build)
        .await
        .ok()
        .flatten()?;
    Some((build.shown(), async move { build.run().await }))
}
