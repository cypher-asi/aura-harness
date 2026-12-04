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
//! 4. At the same time: the loop saves the Processes tab and closes the
//!    traces (within [`super::SAVE_GRACE`]), and `Checking` and the build
//!    check run (skipped outside a source checkout), now that no agent
//!    edits the sources. The saved inbox's write is waited for.
//! 5. `Stopped`. The UI decides what follows: quit, restart, or ask.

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

/// How long a power stop waits for cancelled turns to end and save. A
/// little longer than a plain quit's: the window stays open and shows
/// them ending, and Force quit is there for one that won't.
pub(super) const POWER_GRACE: Duration = Duration::from_secs(5);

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
#[cfg(test)]
pub(super) async fn check_build<F>(
    commands: &mpsc::Sender<UiCommand>,
    stop: PowerStop,
    unfinished: usize,
    build: Option<(String, F)>,
) -> BuildCheck
where
    F: Future<Output = BuildCheck>,
{
    let check = run_check(commands, stop, build).await;
    report_stopped(commands, stop, unfinished, check.clone()).await;
    check
}

/// Run `build` (its command as shown, and the check), unless there is
/// none to run.
pub(super) async fn run_check<F>(
    commands: &mpsc::Sender<UiCommand>,
    stop: PowerStop,
    build: Option<(String, F)>,
) -> BuildCheck
where
    F: Future<Output = BuildCheck>,
{
    match build {
        None => BuildCheck::Skipped,
        Some((command, run)) => {
            info!(%command, "Power stop: checking the build");
            let stage = StopStage::Checking { command };
            let _ = commands
                .send(UiCommand::PowerProgress(PowerProgress { stop, stage }))
                .await;
            run.await
        }
    }
}

/// Tell the UI the stop is over, the build check having gone as `check`.
pub(super) async fn report_stopped(
    commands: &mpsc::Sender<UiCommand>,
    stop: PowerStop,
    unfinished: usize,
    check: BuildCheck,
) {
    info!(?check, unfinished, "Power stop: done");
    let stage = StopStage::Stopped { unfinished, check };
    let _ = commands
        .send(UiCommand::PowerProgress(PowerProgress { stop, stage }))
        .await;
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
