//! Cancelling a channel member's start on a cloud machine, at whatever
//! step it is: waiting for its first work, placing its machine (snapshot,
//! machine, claim, files, record) or held for a retry.
//!
//! # Invariants
//!
//! - **Only the loop settles a start.** A cancel cancels the start's
//!   token and leaves it for [`settled_cancelled`], which the loop runs
//!   when it hears the start's move ended ([`Ended::Move`]). However the
//!   placing ended (done, failed, cut off), a cancelled start is never
//!   failed, held or reported, and never starts its first turn: its
//!   queue was emptied at the cancel.
//! - Managed cleanup releases only the allocation bound to this start's
//!   claim. An uncertain release needs reconciliation. Direct machines
//!   are recalled or destroyed as before. Work waits during cleanup.

use super::*;
use crate::event_loop::inbox;
use aura_engine_cloud::fleet::MachineEnd;
use aura_engine_cloud::hub::StartClaim;
use std::collections::HashMap;

/// What a cancelled start's console and logs say.
pub(super) const CANCELLED_NOTE: &str = "Start cancelled before its first turn.";
/// The reason a cancelled start's machine is let go for.
const CANCELLED: &str = "start cancelled";

/// The member starts under way, and the members whose cancelled start is
/// still being let go of.
#[derive(Default)]
pub(super) struct Starts {
    active: Mutex<HashMap<AgentId, (CancellationToken, StartClaim)>>,
    abandoning: Mutex<HashSet<AgentId>>,
}

impl Starts {
    /// Placement and settlement share the claim for this start only.
    pub(super) fn begin(&self, agent: AgentId) -> (CancellationToken, StartClaim) {
        let start = (CancellationToken::new(), StartClaim::default());
        self.active.lock().insert(agent, start.clone());
        start
    }

    /// Whether `agent` has a start placing its machine, not cancelled.
    fn is_placing(&self, agent: AgentId) -> bool {
        self.active
            .lock()
            .get(&agent)
            .is_some_and(|(token, _)| !token.is_cancelled())
    }

    /// Cancel `agent`'s start; with none known, note a cancelled one when
    /// `settles` (its move is under way, so the loop will settle it).
    /// Returns whether a start was cancelled now.
    fn cancel(&self, agent: AgentId, settles: bool) -> bool {
        let mut active = self.active.lock();
        match active.get(&agent) {
            Some((token, _)) if token.is_cancelled() => false,
            Some((token, _)) => {
                token.cancel();
                true
            }
            None if settles => {
                let token = CancellationToken::new();
                token.cancel();
                active.insert(agent, (token, StartClaim::default()));
                true
            }
            None => false,
        }
    }

    /// Forget `agent`'s start, which ended. Return its claim only if cancelled.
    fn settle(&self, agent: AgentId) -> Option<StartClaim> {
        self.active
            .lock()
            .remove(&agent)
            .and_then(|(token, claim)| token.is_cancelled().then_some(claim))
    }

    /// Whether `agent`'s start or its letting go is under way: archiving
    /// it leaves its machine to that.
    pub(super) fn holds(&self, agent: AgentId) -> bool {
        self.active.lock().contains_key(&agent) || self.abandoning.lock().contains(&agent)
    }

    fn is_abandoning(&self, agent: AgentId) -> bool {
        self.abandoning.lock().contains(&agent)
    }
}

/// Whether `agent`, a channel member, is starting: waiting for its first
/// work to start its machine, placing it, or held for a start's retry.
pub(in crate::event_loop) fn start_under_way(state: &LoopState<'_>, agent: AgentId) -> bool {
    lock(&state.hub.cloud_starts).contains(&agent)
        || state.cloud.shared.starts.is_placing(agent)
        || state.hub.status.is_starting(agent)
        || state.hub.recovery.start_wait(agent)
}

/// Whether `agent`'s cancelled start is still letting go of its machine.
pub(in crate::event_loop) fn is_letting_go(state: &LoopState<'_>, agent: AgentId) -> bool {
    state.cloud.shared.starts.is_abandoning(agent)
}

/// Cancel `agent`'s start wherever it is: its placing stops, its row no
/// longer shows it starting, a held retry is let go, its queue is dropped
/// and whoever else it owes is told it stopped, `why`; work taken back on
/// its way to it is dropped when it arrives. Returns whether a start was
/// under way.
pub(in crate::event_loop) async fn cancel_start(
    state: &mut LoopState<'_>,
    agent: AgentId,
    why: &str,
) -> bool {
    if !start_under_way(state, agent) {
        return false;
    }
    lock(&state.hub.cloud_starts).remove(&agent);
    let settles = state.cloud.is_moving(agent) && !is_letting_go(state, agent);
    state.cloud.shared.starts.cancel(agent, settles);
    if state.hub.recovery.start_wait(agent) {
        state.hub.recovery.release(agent);
        state.hub.inbox.unpark(agent);
        state.hub.status.clear(agent);
    }
    state.hub.recovery.started(agent);
    state.hub.status.set_starting(agent, false);
    let mut dropped = Vec::new();
    while let Some(work) = state.queued.pop_front(agent) {
        if let Work::Prompt { prompt, .. } = work {
            dropped.push(prompt.text);
        }
    }
    crate::event_loop::hud::send_queued(state, agent).await;
    inbox::give_up_cancelled(&state.hub, agent, &dropped, why);
    crate::event_loop::agents::send_agent_list(state).await;
    info!(%agent, "A member's start was cancelled");
    true
}

/// Run `work` until `cancel` fires, if given. `None` when it was
/// cancelled first; work done as the cancel came is still given back.
pub(super) async fn until_cancelled<T>(
    cancel: Option<&CancellationToken>,
    work: impl std::future::Future<Output = T>,
) -> Option<T> {
    let Some(cancel) = cancel else {
        return Some(work.await);
    };
    tokio::select! {
        biased;
        done = work => Some(done),
        () = cancel.cancelled() => None,
    }
}

/// When the loop hears `agent`'s move ended: whether that settles a
/// cancelled start, or the letting go of one. A cancelled start's failure
/// is dropped and what it made is let go ([`abandon`]); either way the
/// caller only starts work sent after the cancel.
pub(super) fn settled_cancelled(state: &LoopState<'_>, agent: AgentId) -> bool {
    let starts = &state.cloud.shared.starts;
    if starts.abandoning.lock().remove(&agent) {
        return true;
    }
    let Some(claim) = starts.settle(agent) else {
        return false;
    };
    state.cloud.shared.failed_starts.lock().remove(&agent);
    state.hub.status.set_starting(agent, false);
    abandon(state, agent, claim);
    true
}

/// Let go of what `agent`'s cancelled start made, held as moving until
/// that is done.
fn abandon(state: &LoopState<'_>, agent: AgentId, claim: StartClaim) {
    let Some(hub) = state.cloud.hub() else {
        return;
    };
    let shared = Arc::clone(&state.cloud.shared);
    shared.starts.abandoning.lock().insert(agent);
    let mark = MoveMark::take(&shared, agent);
    let ui = AgentUi::new(state.commands.clone(), agent);
    let workspace = lock(&state.hub.registry).project_folder(agent);
    tokio::spawn(async move {
        let letting_go = LettingGo {
            hub,
            shared,
            ui,
            workspace,
        };
        if let Some(note) = letting_go.machine_of(agent, &claim).await {
            letting_go
                .ui
                .send(UiCommand::ShowMessage(MessageData::new(
                    MessageRole::System,
                    note,
                )))
                .await;
        }
        drop(mark);
    });
}

/// What letting go of a cancelled start's machine works with.
struct LettingGo {
    hub: Arc<CloudHub>,
    shared: Arc<Shared>,
    ui: AgentUi,
    workspace: Option<PathBuf>,
}

impl LettingGo {
    /// Managed starts can release only their original claim, even if a
    /// different machine is now tracked for this agent.
    async fn machine_of(&self, agent: AgentId, claim: &StartClaim) -> Option<String> {
        if self.hub.fleet().provider().managed_bootstrap().is_some() {
            return match self.hub.cancel_managed_start(agent, claim, CANCELLED).await {
                Ok(Some(machine)) => {
                    self.show_local(agent).await;
                    Some(format!(
                        "Start cancelled; the managed machine {machine} was released."
                    ))
                }
                Ok(None) => None,
                Err(err) => {
                    warn!(%agent, error = %err, "Managed start cancellation needs reconciliation");
                    Some(format!("Start cancelled, but machine release was not confirmed: {err}. Reconcile the managed allocation before retrying."))
                }
            };
        }
        if self.hub.is_placed(agent) {
            return Some(self.recall(agent).await);
        }
        match self.hub.fleet().destroy(&agent.to_hex(), CANCELLED).await {
            Ok(Some(machine)) => {
                info!(%agent, %machine, "Destroyed the machine of a cancelled start");
                Some("Its start was cancelled; the cloud machine made for it was destroyed.".into())
            }
            Ok(None) => {
                info!(%agent, "A cancelled start had made no machine");
                None
            }
            Err(err) => {
                warn!(%agent, error = %err, "Could not destroy the machine of a cancelled start");
                Some(format!(
                    "Its start was cancelled, but the cloud machine made for it could not be \
                     destroyed: {err}"
                ))
            }
        }
    }

    async fn show_local(&self, agent: AgentId) {
        self.shared.stale.lock().insert(agent);
        self.shared.plans.lock().remove(&agent);
        if let Some(workspace) = self.workspace.clone() {
            self.ui.send(UiCommand::SetSandboxRoot(workspace)).await;
        }
    }

    /// Bring `agent`, placed just as its start was cancelled, back here.
    /// It never ran a turn, so moving it without a copy loses nothing.
    async fn recall(&self, agent: AgentId) -> String {
        let boot = BootReporter::none();
        let recalled = match self.hub.recall(agent, CANCELLED, &boot).await {
            Ok(_) => Ok(()),
            Err(err) => {
                info!(%agent, error = %err, "Recalling a cancelled start failed; moving it without a copy");
                self.hub
                    .recall_anyway(agent, CANCELLED, MachineEnd::Destroy, &boot)
                    .await
                    .map(|_| ())
            }
        };
        match recalled {
            Ok(()) => {
                self.show_local(agent).await;
                info!(%agent, "Let go of the machine a cancelled start had placed");
                "Its start was cancelled; the cloud machine it had just started on was let go."
                    .into()
            }
            Err(err) => {
                warn!(%agent, error = %err, "Could not let go of a cancelled start's machine");
                format!(
                    "Its start was cancelled, but the cloud machine it had just started on could \
                     not be let go: {err}. `/cloud destroy` removes it."
                )
            }
        }
    }
}

#[cfg(test)]
impl CloudState {
    /// Begin `agent`'s start as placing it does: its token, its move and
    /// its row. Returns the token the placing would watch.
    pub(in crate::event_loop) fn begin_test_start(
        &self,
        hub: &AgentHub,
        agent: AgentId,
    ) -> CancellationToken {
        self.shared.moving.lock().insert(agent);
        hub.status.begin_start(agent);
        self.shared.starts.begin(agent).0
    }

    /// Whether `agent`'s start or its letting go is under way.
    pub(in crate::event_loop) fn start_holds(&self, agent: AgentId) -> bool {
        self.shared.starts.holds(agent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    /// Sets its flag when dropped.
    struct Dropped(Arc<AtomicBool>);

    impl Drop for Dropped {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    #[tokio::test]
    async fn work_cancelled_while_pending_is_dropped() {
        let token = CancellationToken::new();
        let dropped = Arc::new(AtomicBool::new(false));
        let guard = Dropped(Arc::clone(&dropped));
        let work = async move {
            let _guard = guard;
            std::future::pending::<()>().await;
        };
        token.cancel();
        assert_eq!(until_cancelled(Some(&token), work).await, None);
        assert!(dropped.load(Ordering::SeqCst), "the work went with it");
    }

    #[tokio::test]
    async fn work_done_as_the_cancel_comes_is_given_back() {
        let token = CancellationToken::new();
        token.cancel();
        assert_eq!(until_cancelled(Some(&token), async { 7 }).await, Some(7));
    }

    #[tokio::test]
    async fn work_with_no_token_runs_to_the_end() {
        assert_eq!(until_cancelled(None, async { 7 }).await, Some(7));
    }

    #[test]
    fn replacement_start_does_not_inherit_cancellation() {
        let starts = Starts::default();
        let agent = AgentId::new([4; 32]);
        starts.begin(agent);
        assert!(starts.cancel(agent, false));
        let (replacement, _) = starts.begin(agent);
        assert!(!replacement.is_cancelled());
        assert!(starts.settle(agent).is_none());
        assert!(!starts.holds(agent));
    }

    #[test]
    fn a_cancel_is_seen_by_the_settle_once() {
        let starts = Starts::default();
        let agent = AgentId::new([4; 32]);
        assert!(!starts.cancel(agent, false), "nothing to cancel");
        assert!(!starts.holds(agent));
        let (token, _) = starts.begin(agent);
        assert!(starts.is_placing(agent));
        assert!(starts.cancel(agent, false));
        assert!(token.is_cancelled());
        assert!(!starts.cancel(agent, false), "cancelled once");
        assert!(starts.holds(agent), "until it settles");
        assert!(starts.settle(agent).is_some());
        assert!(starts.settle(agent).is_none(), "settled once");

        assert!(starts.cancel(agent, true), "a move under way settles later");
        assert!(starts.settle(agent).is_some());
        starts.begin(agent);
        assert!(
            starts.settle(agent).is_none(),
            "an uncancelled start settles as before"
        );
    }
}
