//! A member whose start on a cloud machine failed for a reason that won't
//! go away by itself (its project doesn't build, it has no project
//! folder) isn't started again for every message sent to it.
//!
//! # Invariant
//!
//! After such a failure the member stays failed. Work sent to it is turned
//! away at once, its sender told why, with no new start, except:
//! - the user sends it a message themselves, which is a retry;
//! - [`RETRY_BLOCKED_AFTER`] has passed since the last try: one start
//!   tries again, which the hub refuses in seconds, without a builder,
//!   while the merge target's commit is the one that failed to build.
//!
//! Access refusals are held for a manual retry, outside this timer. A
//! machine failure (killed, out of disk, timeout) doesn't block, and
//! neither does a plan limit, which holds the member until it resets.

use super::*;
use crate::event_loop::inbox;
use aura_engine_cloud::CloudError;

/// How long after a blocked start's last try work may try once more.
pub(super) const RETRY_BLOCKED_AFTER: Duration = Duration::from_secs(10 * 60);

/// Who a start is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::event_loop) enum StartCause {
    /// Work sent to the member: its first assignment, mail, a notice
    Work,
    /// A message the user typed to it: a retry, whatever failed before
    User,
    /// The recovery trying once more after a failed start, its work kept
    /// meanwhile ([`crate::event_loop::recover`])
    Retry,
    /// An explicit retry after a fleet access or sign-in refusal.
    Manual,
}

/// What can get a failed start going again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StartRetry {
    Machine,
    Project,
    CloudBinary,
    Manual,
    /// A plan or credit limit stopped it: the limit's reset, a linked
    /// account or a working model call, never the start's own timer
    PlanLimit,
}

/// Why a start failed, and what it waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StartFailure {
    pub(super) why: String,
    pub(super) retry: StartRetry,
}

impl From<CloudError> for StartFailure {
    fn from(err: CloudError) -> Self {
        // What the node said, not its name: a machine's name can hold
        // any digits.
        let spent = |message: &str| {
            crate::event_loop::recover::names_a_spent_limit(&message.to_ascii_lowercase())
        };
        let retry = match &err {
            // Every account is out, or the new machine's first model call
            // was refused for its account's limit: no launch gets past it.
            CloudError::PlanLimit(_) => StartRetry::PlanLimit,
            CloudError::Node { message, .. } if spent(message) => StartRetry::PlanLimit,
            CloudError::UnconfirmedBootstrap(_)
            | CloudError::SlotOccupied(_)
            | CloudError::VmRefused { .. }
            | CloudError::FleetDenied(_)
            | CloudError::FreshSignInRequired(_) => StartRetry::Manual,
            CloudError::Launch(_) if err.is_retryable_launch() => StartRetry::Machine,
            CloudError::Launch(_) => StartRetry::Manual,
            _ if err.is_cloud_binary() => StartRetry::CloudBinary,
            _ if aura_engine_cloud::exec_errors::is_transient(&err) => StartRetry::Machine,
            _ => StartRetry::Project,
        };
        Self {
            why: err.to_string(),
            retry,
        }
    }
}

/// `work`, a placement, given up as failed after `limit`: its error, and
/// whether that was transient. Taking too long is. The time `snapshot`
/// says the project snapshot stage ran isn't counted: every start of a
/// project waits on its one build, which has limits of its own (each
/// step's), and a first build can take longer than a start may.
pub(super) async fn start_within<T>(
    limit: Duration,
    snapshot: tokio::sync::watch::Receiver<bool>,
    work: impl std::future::Future<Output = aura_engine_cloud::CloudResult<T>>,
) -> Result<T, StartFailure> {
    match unpaused_within(limit, snapshot, work).await {
        Some(Ok(done)) => Ok(done),
        Some(Err(err)) => Err(err.into()),
        None => Err(StartFailure {
            why: format!(
                "the machine did not start within {} minutes",
                limit.as_secs() / 60
            ),
            retry: StartRetry::Machine,
        }),
    }
}

/// `work`'s output, unless `limit` passes first, counting only the time
/// `paused` says false.
async fn unpaused_within<T>(
    limit: Duration,
    mut paused: tokio::sync::watch::Receiver<bool>,
    work: impl std::future::Future<Output = T>,
) -> Option<T> {
    tokio::pin!(work);
    let mut left = limit;
    loop {
        let stopped = *paused.borrow_and_update();
        let since = tokio::time::Instant::now();
        tokio::select! {
            done = &mut work => return Some(done),
            () = tokio::time::sleep(left), if !stopped => return None,
            changed = paused.changed() => {
                if !stopped {
                    left = left.saturating_sub(since.elapsed());
                }
                if changed.is_err() {
                    return tokio::time::timeout(left, work).await.ok();
                }
            }
        }
    }
}

/// A reporter passing on to `boot` what it is sent, and whether the
/// project snapshot stage runs now, by what it was sent.
pub(super) fn watch_snapshot_stage(
    boot: &BootReporter,
) -> (BootReporter, tokio::sync::watch::Receiver<bool>) {
    let (watched, mut events) = BootReporter::channel();
    let (running, snapshot) = tokio::sync::watch::channel(false);
    let boot = boot.clone();
    tokio::spawn(async move {
        while let Some(event) = events.recv().await {
            if let BootEvent::Stage {
                stage: BootStage::Snapshot,
                state,
            } = &event
            {
                running.send_replace(matches!(state, StageState::Started));
            }
            boot.send(event);
        }
    });
    (watched, snapshot)
}

/// Whether `agent` may start now, for `cause`. When it may not, its work
/// was turned away: its sender told, its chat too.
pub(super) async fn may_start(
    state: &mut LoopState<'_>,
    agent: AgentId,
    cause: StartCause,
) -> bool {
    if state.hub.inbox.is_stopped(agent) {
        return false;
    }
    if cause != StartCause::Work {
        state.hub.status.unblock_start(agent);
        return true;
    }
    let now = aura_core_types::time::now_ms();
    let after = u64::try_from(RETRY_BLOCKED_AFTER.as_millis()).unwrap_or(u64::MAX);
    let Some(why) = state.hub.status.blocked_start(agent, now, after) else {
        return true;
    };
    info!(%agent, "Its last start failed for good; turning work away without a new start");
    let note = blocked_note(&why);
    while state.queued.pop_front(agent).is_some() {}
    crate::event_loop::hud::send_queued(state, agent).await;
    inbox::give_up_all(&state.hub, agent, &note);
    AgentUi::new(state.commands.clone(), agent)
        .send(UiCommand::ShowError(note))
        .await;
    false
}

/// What work turned away from a member whose last start failed, `why`,
/// says.
fn blocked_note(why: &str) -> String {
    let why = why.trim().trim_end_matches('.');
    format!(
        "Not started again: its last start on a cloud machine failed ({why}), and would \
         fail the same way. It tries once more by itself after {} minutes, or right away \
         when you send it a message yourself.",
        RETRY_BLOCKED_AFTER.as_secs() / 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::{sleep, Instant};

    /// A start's snapshot stage that never runs.
    fn no_snapshot() -> tokio::sync::watch::Receiver<bool> {
        tokio::sync::watch::channel(false).1
    }

    #[tokio::test(start_paused = true)]
    async fn time_on_the_project_snapshot_is_not_counted() {
        let minutes = |n: u64| Duration::from_secs(n * 60);
        let (stage, snapshot) = tokio::sync::watch::channel(false);
        let cold = async {
            sleep(minutes(1)).await;
            stage.send_replace(true);
            sleep(minutes(90)).await;
            stage.send_replace(false);
            sleep(minutes(5)).await;
            Ok(7)
        };
        assert_eq!(start_within(START_TIMEOUT, snapshot, cold).await, Ok(7));

        let (stage, snapshot) = tokio::sync::watch::channel(false);
        let stuck = async {
            sleep(minutes(15)).await;
            stage.send_replace(true);
            sleep(minutes(30)).await;
            stage.send_replace(false);
            std::future::pending::<aura_engine_cloud::CloudResult<()>>().await
        };
        let began = Instant::now();
        let failed = start_within(START_TIMEOUT, snapshot, stuck).await;
        assert!(matches!(
            failed,
            Err(StartFailure {
                retry: StartRetry::Machine,
                ..
            })
        ));
        assert_eq!(
            began.elapsed(),
            minutes(50),
            "20 counted, 30 on the snapshot"
        );
    }

    #[tokio::test]
    async fn the_snapshot_stage_is_watched_on_its_way_to_the_console() {
        let (boot, mut console) = BootReporter::channel();
        let (watched, mut snapshot) = watch_snapshot_stage(&boot);
        watched.begin(BootStage::Snapshot);
        snapshot.changed().await.expect("began");
        assert!(*snapshot.borrow_and_update());
        watched.finish(BootStage::Snapshot, 5);
        snapshot.changed().await.expect("ended");
        assert!(!*snapshot.borrow_and_update());
        drop((watched, boot));
        let mut shown = Vec::new();
        while let Some(event) = console.recv().await {
            shown.push(event);
        }
        assert_eq!(shown.len(), 2, "{shown:?}");
    }

    /// A launch failure is retried by itself only when the server asks for
    /// a retry and nothing was left behind; its message is shown as sent.
    #[test]
    fn launch_failures_retry_only_when_asked_and_clean() {
        use aura_launch::wire::{messages, CleanupState, Next};
        let launch = |failure| aura_engine_cloud::CloudError::Launch(Box::new(failure));
        let clean = messages::slot_contended().with_cleanup(CleanupState::Done);
        let pending = messages::slot_contended().with_cleanup(messages::pending_cleanup(&[
            messages::Remaining::Reservation,
        ]));
        let mut asks_admin = messages::slot_contended();
        asks_admin.next = Next::AskAdmin;
        let table = [
            (clean, StartRetry::Machine),
            (pending, StartRetry::Manual),
            (asks_admin, StartRetry::Manual),
        ];
        for (failure, retry) in table {
            let shown = failure.to_string();
            let start = StartFailure::from(launch(failure));
            assert_eq!(start.retry, retry, "{shown}");
            assert_eq!(start.why, shown);
        }
    }

    #[test]
    fn vm_refusal_never_schedules_another_launch() {
        assert_eq!(
            StartFailure::from(aura_engine_cloud::CloudError::SlotOccupied(
                "occupied".into()
            ))
            .retry,
            StartRetry::Manual
        );
        let failed = StartFailure::from(aura_engine_cloud::CloudError::VmRefused {
            action: "bootstrap",
            reason: "VM slot occupied.".into(),
        });
        assert_eq!(failed.retry, StartRetry::Manual);
    }

    #[tokio::test]
    async fn a_start_that_never_ends_fails_as_transient() {
        let stuck = std::future::pending::<aura_engine_cloud::CloudResult<()>>();
        let failed = start_within(Duration::from_millis(10), no_snapshot(), stuck).await;
        assert_eq!(
            failed,
            Err(StartFailure {
                why: "the machine did not start within 0 minutes".to_string(),
                retry: StartRetry::Machine,
            })
        );
        let compile = aura_engine_cloud::CloudError::ExecFailed {
            machine: "b".into(),
            command: "cargo test --workspace --no-run".into(),
            exit_code: 101,
            stderr: "error[E0063]: missing field `run_started`".into(),
        };
        let refused = start_within(START_TIMEOUT, no_snapshot(), async {
            Err::<(), _>(compile)
        })
        .await;
        assert!(matches!(
            refused,
            Err(StartFailure {
                retry: StartRetry::Project,
                ..
            })
        ));
        // A builder boxd couldn't bring up is the machine's doing, not the
        // project's: the fast retry, not a 10-minute block.
        let pending = aura_engine_cloud::CloudError::Rpc {
            op: "Exec",
            code: "FailedPrecondition".into(),
            message: "wake timed out: VM d36b1950 still pending".into(),
        };
        let pending = start_within(START_TIMEOUT, no_snapshot(), async {
            Err::<(), _>(pending)
        })
        .await;
        assert!(matches!(
            pending,
            Err(StartFailure {
                retry: StartRetry::Machine,
                ..
            })
        ));
        let started = start_within(START_TIMEOUT, no_snapshot(), async { Ok(7) }).await;
        assert_eq!(started, Ok(7));
    }

    #[tokio::test]
    async fn a_start_the_cloud_build_failed_says_so() {
        let stale = aura_engine_cloud::CloudError::StaleBinary {
            path: "/home/u/.aura/cloud/bin/aura".into(),
            has: 1,
            needs: 2,
            install_to: "/home/u/.aura/cloud/bin/aura".into(),
        };
        let refused =
            start_within(START_TIMEOUT, no_snapshot(), async { Err::<(), _>(stale) }).await;
        assert!(matches!(
            refused,
            Err(StartFailure {
                retry: StartRetry::CloudBinary,
                ..
            })
        ));
        let compile = aura_engine_cloud::CloudError::ExecFailed {
            machine: "b".into(),
            command: "cargo test --workspace --no-run".into(),
            exit_code: 101,
            stderr: "error[E0063]".into(),
        };
        let compile = start_within(START_TIMEOUT, no_snapshot(), async {
            Err::<(), _>(compile)
        })
        .await;
        assert!(matches!(
            compile,
            Err(StartFailure {
                retry: StartRetry::Project,
                ..
            })
        ));
    }
}
