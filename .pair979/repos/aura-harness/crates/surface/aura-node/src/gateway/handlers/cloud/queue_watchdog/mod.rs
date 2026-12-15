//! The runner machine's watchdog (`docs/merge-queue-roadmap.md` §3.1,
//! second half): a node whose merge queue runner stops renewing its
//! landing lease is restarted by the machine, well before the lease runs
//! out, with no hub and no Stop pressed.
//!
//! The node runs as the systemd unit `aura-node.service` on a runner
//! machine (`aura-engine-cloud` `queue_runner/boot.rs`), which restarts it
//! after a failure, and it starts the runner from its kept spec when it
//! starts ([`super::queue_boot`]). So the watchdog only has to end the
//! process: every [`PING_EVERY`] it reads how long the runner's lease call
//! under way has waited ([`QueueRunner::renewal_waited`]). Under
//! [`RESTART_AFTER`] it pings systemd's watchdog; at it, it stops the
//! runner ([`QueueRunner::stop_for_trouble`]: the spec is kept and the
//! lease isn't given up) and exits with [`STALL_EXIT`], and systemd starts
//! the node again.
//!
//! ## Invariants
//!
//! - Only a lease call still pending counts, never the time since the
//!   last renewal: a long build between renewals, a drain or an idle queue
//!   is healthy (as in the processor's own cut-off, RUS308's
//!   `processor/watchdog.rs`).
//! - [`RESTART_AFTER`] is longer than one git call may take
//!   (`GIT_TIMEOUT`, 5 min), so a renewal git would end on its own is
//!   never cut short, and shorter than the lease's ttl (10 min) by the
//!   time a restart takes (a stop of at most [`STOP_LIMIT`], systemd's
//!   5 s, a start of at most 60 s): the restarted runner renews the lease
//!   as the same owner before any other queue may take it.
//! - The node turns systemd's watchdog on itself ([`WATCHDOG_USEC`]) only
//!   once it pings, so a unit never kills a node that doesn't: an older
//!   node under a newer unit is left alone. A node wedged as a whole (no
//!   ping for [`WATCHDOG_USEC`]) is killed and restarted by systemd.
//! - It runs only on a cloud node systemd started with notifications
//!   allowed (`NOTIFY_SOCKET`); elsewhere the processor's own cut-off is
//!   the guard.
//! - A runner slot taken (a start or restart under way, each within its
//!   own time limit) or empty is healthy.
//! - A watchdog restart uses up one of the running entry's attempts
//!   (`docs/merge-queue-roadmap.md` §3.3): it is a recycle for trouble,
//!   not a planned stop, so an entry whose run keeps stalling the lease
//!   still fails after three, as after a crash.
//!
//! [`QueueRunner::renewal_waited`]: aura_exec_merge_queue::runner::QueueRunner::renewal_waited
//! [`QueueRunner::stop_for_trouble`]: aura_exec_merge_queue::runner::QueueRunner::stop_for_trouble

#[cfg(test)]
mod tests;

use super::*;
use aura_engine_cloud::sd_notify::{Notifier, Notify};
use std::future::Future;

/// How often the watchdog looks and pings.
pub(super) const PING_EVERY: Duration = Duration::from_secs(20);
/// How long one lease call may wait before the node restarts.
pub(super) const RESTART_AFTER: Duration = Duration::from_secs(6 * 60);
/// systemd's watchdog, which the node turns on: no ping for this long and
/// systemd kills the node and starts it again (2 min, in µs).
pub(super) const WATCHDOG_USEC: u64 = 120_000_000;
/// Longest the stop before the restart may take; the runner's own stop
/// aborts its processor after 30 s.
pub(super) const STOP_LIMIT: Duration = Duration::from_secs(45);
/// The node's exit status for a restart: `EX_TEMPFAIL`, a failure, so
/// `Restart=on-failure` starts it again.
pub(super) const STALL_EXIT: i32 = 75;
/// What the entry the restart cut off says, charged one attempt.
pub(super) const WHY: &str = "restarted by the machine watchdog: its lease renewal stalled";

/// What the watchdog watches: the node's runner slot, a fake in tests.
pub(super) trait Watched: Send + Sync {
    /// How long the hosted runner's lease call under way has waited;
    /// `None` with no runner, or its slot taken.
    fn renewal_waited(&self) -> Option<Duration>;

    /// Stop the hosted runner, keeping its spec and its lease, and charge
    /// its running entry one attempt.
    fn stop_runner(&self) -> impl Future<Output = ()> + Send;
}

/// The node's runner slot.
pub(super) struct HostedRunner(pub(super) RouterState);

impl Watched for HostedRunner {
    fn renewal_waited(&self) -> Option<Duration> {
        let slot = self.0.queue.try_lock().ok()?;
        slot.as_ref().map(|runner| runner.renewal_waited())
    }

    async fn stop_runner(&self) {
        let running = self.0.queue.lock().await.take();
        if let Some(running) = running {
            running.stop_for_trouble(WHY).await;
        }
    }
}

/// Watch this node's runner until its renewal stalls, then stop it and
/// end the process for systemd to start again. Returns at once when
/// systemd doesn't listen.
pub(in crate::gateway) async fn watch_queue(state: RouterState) {
    let Some(notifier) = Notifier::from_env() else {
        tracing::debug!("No systemd to notify; the merge queue's machine watchdog is off");
        return;
    };
    tracing::info!(
        restart_after_s = RESTART_AFTER.as_secs(),
        "The merge queue's machine watchdog is on"
    );
    let status = restart_when_stalled(&HostedRunner(state), &notifier, PING_EVERY).await;
    std::process::exit(status);
}

/// Ping `notifier` every `every` until `watched`'s renewal stalls, then
/// stop its runner (within [`STOP_LIMIT`]); the exit status the process
/// ends with.
async fn restart_when_stalled(
    watched: &impl Watched,
    notifier: &dyn Notify,
    every: Duration,
) -> i32 {
    let waited = watch(watched, notifier, every).await;
    tracing::error!(
        waited_s = waited.as_secs(),
        "The merge queue's lease renewal stalled; restarting the node before the lease runs out"
    );
    notifier.notify("STATUS=Restarting: the merge queue's lease renewal stalled");
    if tokio::time::timeout(STOP_LIMIT, watched.stop_runner())
        .await
        .is_err()
    {
        tracing::warn!(
            limit_s = STOP_LIMIT.as_secs(),
            "The merge queue runner didn't stop in time; restarting anyway"
        );
    }
    STALL_EXIT
}

/// Turn systemd's watchdog on, then ping it every `every` while
/// `watched`'s renewals are healthy; how long the one that stalled waited.
async fn watch(watched: &impl Watched, notifier: &dyn Notify, every: Duration) -> Duration {
    notifier.notify(&format!("WATCHDOG_USEC={WATCHDOG_USEC}"));
    let mut look = tokio::time::interval(every);
    look.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        look.tick().await;
        match watched.renewal_waited() {
            Some(waited) if waited >= RESTART_AFTER => return waited,
            _ => notifier.notify("WATCHDOG=1"),
        }
    }
}
