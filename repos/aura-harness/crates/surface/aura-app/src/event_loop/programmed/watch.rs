//! The supervisor's watch: every [`EVERY`], off the runtime's threads,
//! read whether the supervisor still runs and what it did lately, and
//! send AGENTS and MEMBERS its instance when that changed. So the panel
//! says when the supervisor died or went stale, not only that one
//! started this run.

use super::supervisor::{self, Liveness, Supervisor};
use crate::app_log::supervision::{SeqClock, SupervisorStatus};
use crate::event_loop::AgentHub;
use aura_ui::events::{InstanceEvent, UiCommand};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// How often the supervisor is looked at.
const EVERY: Duration = Duration::from_secs(10);

/// Watch this run's supervisor until `quit`, when one started it.
pub(crate) fn start_supervisor_watch(
    hub: &Arc<AgentHub>,
    commands: mpsc::Sender<UiCommand>,
    quit: CancellationToken,
) {
    let seen = supervisor::seen();
    if !seen.on {
        return;
    }
    let hub = Arc::clone(hub);
    tokio::spawn(async move {
        let mut clock = SeqClock::default();
        let mut ticks = tokio::time::interval(EVERY);
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                () = quit.cancelled() => return,
                _ = ticks.tick() => {}
            }
            let (status, recent) = read(seen).await;
            let liveness = liveness_now(seen, status.as_ref(), &mut clock, Instant::now());
            if !super::set_supervisor(liveness, recent) {
                continue;
            }
            let instances = UiCommand::SetProgrammedInstances(super::all());
            if commands.send(instances).await.is_err() {
                // The UI closed: nobody is left to tell.
                return;
            }
            crate::event_loop::channels::send_channels(&hub).await;
        }
    });
}

/// The supervisor's status and its RECENT, read on a blocking thread.
async fn read(seen: &'static Supervisor) -> (Option<SupervisorStatus>, Vec<InstanceEvent>) {
    let paths = super::supervisor_journal_paths();
    tokio::task::spawn_blocking(move || {
        let status = seen
            .run
            .as_ref()
            .and_then(|(dir, _)| supervisor::read_status(dir));
        let recent = paths
            .map(|paths| supervisor::recent_across(&paths))
            .unwrap_or_default();
        (status, recent)
    })
    .await
    .unwrap_or_default()
}

/// How the supervisor `seen` stands at `now`, given its `status` and the
/// `clock` that ages it.
pub(super) fn liveness_now(
    seen: &Supervisor,
    status: Option<&SupervisorStatus>,
    clock: &mut SeqClock,
    now: Instant,
) -> Liveness {
    let pid = seen.run.as_ref().map(|(_, pid)| *pid);
    let silent = clock.see(status.map(|status| (status.pid, status.seq)), now);
    supervisor::liveness(pid, supervisor::parent_pid(), silent)
}
