//! The loop's end, once it stopped taking events: everything stops at a
//! safe point, as fast as the slowest piece allows rather than the sum
//! of them, and within the loop's graces.
//!
//! ## Order
//!
//! 1. The saved inbox is taken at once, with the turns still under way
//!    (so they resume on the next start), and its write starts.
//! 2. Meanwhile the turns are cancelled and waited for
//!    ([`super::SHUTDOWN_GRACE`], or [`super::power_stop::POWER_GRACE`]),
//!    with the merge queue processors stopping alongside and every
//!    foreground command killed ([`super::lifecycle`]).
//! 3. Then, at the same time, within [`super::SAVE_GRACE`]: the
//!    Processes tab is saved and the run traces are closed. A power stop
//!    checks the build alongside them, now that no agent edits the
//!    sources.
//! 4. The inbox's write is waited for, never cut off; a power stop then
//!    tells the UI it is over.
//!
//! ## What must finish
//!
//! The inbox write and the commands' kills are awaited whatever they
//! take. Everything else is bounded: a turn cut off resumes from its last
//! checkpoint, a merge run cut off is recovered by the next processor,
//! and a Processes tab or trace write cut off leaves the last whole file
//! (each is replaced whole).

use super::lifecycle::shut_down;
use super::power_stop::{self, LoopEnd};
use super::turns::WorkDone;
use super::{inbox, LoopState, SAVE_GRACE};
use crate::shutdown::{stop_together, Piece, Steps};
use aura_ui::events::{BuildCheck, PowerStop};
use std::sync::Arc;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::warn;

/// What the loop's end works with besides its state.
pub(super) struct Ending<'a> {
    /// How the loop ended
    pub end: LoopEnd,
    /// Where the turns report that they ended
    pub done_rx: &'a mut mpsc::Receiver<WorkDone>,
    /// The session's quit token, which a power stop cancels itself
    pub quit: &'a CancellationToken,
    /// The Processes tab's publisher, stopped once the turns are
    pub publisher: Option<JoinHandle<()>>,
}

/// Stop everything as [the module](self) says, timing each step.
pub(super) async fn wind_down(state: &mut LoopState<'_>, ending: Ending<'_>) {
    let mut steps = Steps::start("event loop");
    let Ending {
        end,
        done_rx,
        quit,
        publisher,
    } = ending;
    state.stop_side_panels();
    let inbox_write = inbox::start_flush(state);
    let unfinished = match end {
        LoopEnd::Quit => shut_down(state, done_rx).await,
        LoopEnd::Power(stop) => power_stop::stop_work(state, done_rx, quit, stop).await,
    };
    steps.mark("turns");
    if let Some(publisher) = publisher {
        publisher.abort();
    }
    let check = match end {
        LoopEnd::Quit => None,
        LoopEnd::Power(stop) => Some(stop),
    };
    let (saved, check) = tokio::join!(save_and_close(state), check_build(state, check));
    for (piece, took) in saved.ended {
        steps.record(piece, took);
    }
    steps.mark("saves");
    if let Some(write) = inbox_write {
        if let Err(error) = write.await {
            warn!(%error, "Saving the inbox did not finish");
        }
    }
    steps.mark("inbox save");
    if let (LoopEnd::Power(stop), Some(check)) = (end, check) {
        power_stop::report_stopped(state.commands, stop, unfinished, check).await;
    }
    steps.report();
}

/// Save the Processes tab and close the run traces at the same time,
/// waiting for them at most [`SAVE_GRACE`].
async fn save_and_close(state: &LoopState<'_>) -> crate::shutdown::Stopped {
    let deadline = tokio::time::Instant::now() + SAVE_GRACE;
    let processes = Arc::clone(&state.processes);
    let hub = Arc::clone(&state.hub);
    let pieces: Vec<Piece<'static>> = vec![
        (
            "processes save",
            Box::pin(async move {
                let _ = tokio::task::spawn_blocking(move || processes.save()).await;
            }),
        ),
        (
            "traces",
            Box::pin(async move {
                hub.traces.close_all_within(deadline).await;
            }),
        ),
    ];
    stop_together(deadline, pieces).await
}

/// A power stop's build check, run while the saves are; `None` for a
/// plain quit, which checks nothing.
async fn check_build(state: &LoopState<'_>, stop: Option<PowerStop>) -> Option<BuildCheck> {
    let stop = stop?;
    let build = power_stop::current_build().await;
    Some(power_stop::run_check(state.commands, stop, build).await)
}
