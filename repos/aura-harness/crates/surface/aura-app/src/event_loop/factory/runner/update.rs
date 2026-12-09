//! Giving a busy cloud runner the hub's newer aura build between entries
//! (`docs/merge-queue-runner.md` §3), rather than only once it is idle: a
//! runner that landed all evening kept a build from before the q824 fix
//! and hung the same way at q844.
//!
//! # Invariants
//!
//! - A busy runner is recycled onto the hub's build only once it said it
//!   is drained (`RunnerLink::drain`): no run is under way, so nothing is
//!   cut off mid-push. Its drain is held for [`UPGRADE_HOLD`] while its
//!   machine goes to sleep; should it run out anyway, a cut-off run is
//!   recovered as after any recycle, and lands once.
//! - Each ask holds the runner for [`DRAIN_HOLD`] only, renewed by the
//!   next poll: the app asks only while the supervisor calls for it
//!   ([`Action::Drain`]), so a hub that goes away, or trouble the ladder
//!   acts on, leaves a runner that goes on by itself.
//! - A runner that refuses (a build from before the call) is never asked
//!   again: it keeps its build until it is idle, as before.
//! - The lease stays the runner's throughout and the hub's gate shut.
//! - Whether the runner is behind is asked again every poll
//!   ([`RunnerHook::recheck_build`]), not only at its link: a hub that
//!   rebuilds its cloud build after linking a runner upgrades it too
//!   (2026-12-05: linked at 00:29, rebuilt at 00:35, never upgraded).
//! - A runner is never called up to date while the hub's own build isn't
//!   known (a rebuild, or the adoption of a runner's build, runs): the
//!   answer is unknown, and the poll looks again within
//!   [`UNKNOWN_BUILD_POLL`], however idle the runner (2026-12-08: an idle
//!   runner linked against the build being replaced kept it 16 minutes).
//! - The runner's queue is mirrored once more just before its machine is
//!   recycled onto the hub's build ([`RunnerHook::climb_mirrored`]), so
//!   the end of the run it finished reaches the hub: the upgrade waits
//!   for a later poll while that mirror fails or a run is under way
//!   there. A drained runner whose entry still runs never saved that
//!   run's end (2026-12-08: q1457, on a full disk); no wait brings it, so
//!   it is upgraded and recovers the run.

use super::supervisor::{Action, Facts, Ladder};
use super::{lock, PollJob, RunnerHook, POLL_PAGE, RESTART_AFTER};
use aura_engine_cloud::hub::queue_runner::{BuildNow, HubBuild};
use aura_exec_merge_queue::runner::RunnerLink;
use aura_exec_merge_queue::EntryId;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// How long one drain ask holds the runner: renewed by every poll.
const DRAIN_HOLD: Duration = Duration::from_secs(2 * 60);
/// How long the drain holds while the runner's machine goes to sleep.
const UPGRADE_HOLD: Duration = Duration::from_secs(10 * 60);
/// How long the poll waits at most while the hub's own build isn't known.
pub(super) const UNKNOWN_BUILD_POLL: Duration = Duration::from_secs(60);

/// The builds a runner was linked with: what its node said it runs, and
/// the hub's cloud build then.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct LinkedBuild {
    pub(super) node: Option<String>,
    pub(super) hub: HubBuild,
}

/// What the linked runner's drain says; a new link starts it over.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Drain {
    /// It said it is drained
    pub(super) drained: bool,
    /// It refused the drain
    pub(super) refused: bool,
}

impl Drain {
    /// After the runner answered a drain ask with `answer`.
    fn answered<E>(&mut self, answer: &Result<bool, E>) {
        match answer {
            Ok(drained) => self.drained = *drained,
            Err(_) => {
                *self = Self {
                    drained: false,
                    refused: true,
                }
            }
        }
    }
}

impl RunnerHook {
    /// Compare the linked runner's build with the hub's cloud build again,
    /// and mark it outdated when the hub's changed since its link; while
    /// the hub's isn't known, the poll looks again soon.
    pub(super) async fn recheck_build(&self) {
        let Some(cloud) = super::cloud() else {
            return;
        };
        let Some(linked) = lock(&self.linked_build).clone() else {
            return;
        };
        let now = cloud
            .runner_outdated_now(linked.node.as_deref(), &linked.hub)
            .await;
        self.hub_build_now(now);
    }

    /// What the hub's cloud build is `now` against the linked runner's.
    pub(super) fn hub_build_now(&self, now: BuildNow) {
        let unknown = now == BuildNow::Unknown;
        if unknown && !self.hub_build_unknown.swap(true, Ordering::SeqCst) {
            info!("The hub's own cloud build isn't known yet; whether the merge queue runner runs it is asked again soon");
        }
        if !unknown {
            self.hub_build_unknown.store(false, Ordering::SeqCst);
        }
        if let BuildNow::Changed(outdated) = now {
            self.hub_rebuilt(outdated);
        }
    }

    /// The hub's cloud build is `outdated` now, when its node runs another
    /// and the hub's changed since the link; `None` leaves what the link
    /// found.
    pub(super) fn hub_rebuilt(&self, outdated: Option<String>) {
        let Some(build) = outdated else {
            return;
        };
        {
            let mut current = lock(&self.outdated);
            if current.as_deref() == Some(build.as_str()) {
                return;
            }
            *current = Some(build.clone());
        }
        info!(hub_build = %build, "The hub's cloud build changed since the merge queue runner was linked; it takes the new one between entries");
        self.show(super::status::Shown::fell_behind);
    }

    /// Take `action`, or start a runner that isn't `healthy` again every
    /// [`RESTART_AFTER`] since it was `tried`; whether the poll waits
    /// before the next (`false` after a hand-back).
    pub(super) async fn take(
        &self,
        action: Action,
        healthy: bool,
        job: &PollJob,
        (tried, opened): (&mut Option<Instant>, Instant),
    ) -> bool {
        match action {
            Action::HandBack { why } => {
                self.stop_because(Some(&why)).await;
                return false;
            }
            Action::Recycle { .. } => {
                self.recycle(job).await;
                *tried = Some(Instant::now());
            }
            Action::Upgrade => {
                self.hold_drain().await;
                self.recycle(job).await;
                *tried = Some(Instant::now());
            }
            Action::Drain => self.ask_drain().await,
            Action::RollBack {
                build,
                previous,
                why,
            } => self.roll_back(job, &build, previous.as_deref(), &why).await,
            Action::Wait if !healthy && tried.is_none_or(|at| at.elapsed() >= RESTART_AFTER) => {
                self.try_start(job, tried, opened).await;
            }
            Action::Wait => {}
        }
        true
    }

    /// Ask the linked runner to finish its run and start no other for
    /// [`DRAIN_HOLD`]; once it says it is drained, the next poll upgrades
    /// it, at once.
    async fn ask_drain(&self) {
        let Some(link) = self.link.read().await.clone() else {
            return;
        };
        let answer = link.drain(DRAIN_HOLD).await;
        match &answer {
            Ok(true) => {
                info!("The merge queue runner on an older build is drained; upgrading it");
                self.wake.notify_one();
            }
            Ok(false) if !lock(&self.drain).drained => {
                info!("The merge queue runner runs an older aura build; it finishes its run, then takes the hub's");
            }
            Ok(false) => {}
            Err(error) => {
                info!(%error, "The merge queue runner can't be drained; it keeps its build until it is idle");
            }
        }
        lock(&self.drain).answered(&answer);
    }

    /// Hold a drained runner's drain while its machine goes to sleep.
    async fn hold_drain(&self) {
        if !lock(&self.drain).drained {
            return;
        }
        let Some(link) = self.link.read().await.clone() else {
            return;
        };
        if let Err(error) = link.drain(UPGRADE_HOLD).await {
            warn!(%error, "Could not hold the merge queue runner's drain; recycling it all the same");
        }
    }

    /// [`RunnerHook::climb`], with the runner's queue on `link` mirrored
    /// once more when the step is [`Action::Upgrade`]
    /// ([`Self::mirrored_last`]), and the entries that mirror added. An
    /// upgrade that mirror doesn't allow waits, isn't counted as tried,
    /// and the runner is asked to drain again: a later poll upgrades it.
    pub(super) async fn climb_mirrored(
        &self,
        facts: &Facts,
        ladder: &mut Ladder,
        link: Option<&RunnerLink>,
    ) -> (Action, Vec<EntryId>) {
        let tried = (ladder.upgraded_at, ladder.upgraded_to.clone());
        let action = self.climb(facts, ladder);
        if action != Action::Upgrade {
            return (action, Vec::new());
        }
        let (allowed, added) = self.mirrored_last(link).await;
        if allowed {
            return (action, added);
        }
        (ladder.upgraded_at, ladder.upgraded_to) = tried;
        super::ladder::save(&self.ladder_path, ladder);
        lock(&self.drain).drained = false;
        (Action::Wait, added)
    }

    /// Mirror the runner's queue on `link` once more before its machine is
    /// recycled ([`RunnerLink::mirror_last`]): whether it may be now, and
    /// the entries the mirror added. Not while the mirror fails, nor while
    /// a run is under way there. A drained runner that still has an entry
    /// running couldn't save that run's end (a full disk): no wait brings
    /// it, so it is recycled all the same, and recovers the run.
    async fn mirrored_last(&self, link: Option<&RunnerLink>) -> (bool, Vec<EntryId>) {
        let Some(link) = link else {
            return (false, Vec::new());
        };
        let last = match link.mirror_last(POLL_PAGE).await {
            Ok(last) => last,
            Err(error) => {
                warn!(%error, "Could not mirror the merge queue runner's queue before upgrading it; it is upgraded after a later poll");
                return (false, Vec::new());
            }
        };
        let allowed = match &last.running {
            None => true,
            Some(entry) if last.drained => {
                warn!(%entry, "The drained merge queue runner never saved the end of its run; upgrading it all the same, and it recovers the run");
                true
            }
            Some(entry) => {
                info!(%entry, "The merge queue runner runs an entry since its last poll; it is upgraded once that run's end is mirrored");
                false
            }
        };
        (allowed, last.added)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drain_answer_says_drained_or_refused() {
        let mut drain = Drain::default();
        drain.answered::<()>(&Ok(false));
        assert_eq!(drain, Drain::default());
        drain.answered::<()>(&Ok(true));
        assert!(drain.drained);
        drain.answered(&Err("404"));
        assert_eq!(
            drain,
            Drain {
                drained: false,
                refused: true
            }
        );
    }
}
