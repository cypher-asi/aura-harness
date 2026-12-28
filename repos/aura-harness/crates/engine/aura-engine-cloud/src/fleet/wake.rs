//! Waking machines, the work that keeps them awake, and idle sleep.

mod resume;

use crate::boot::BootReporter;
use crate::error::{CloudError, CloudResult};
use crate::provider::{MachineInfo, MachineStatus};
use aura_core_types::time::now_ms;
use aura_core_types::{VmEvent, VmPayload};
use std::sync::Arc;
use std::time::Instant;

use super::claim::Accept;
use super::model_revision::WakeRevision;
use super::{Entry, MachineView, VmFleet, VmState, RECLAIM_AFTER};

/// What waking needs from an agent's machine entry.
struct WakeTarget {
    machine: MachineInfo,
    state: VmState,
    ledger: String,
    /// Whether its node holds a token already.
    claimed: bool,
    /// Whether its node holds the plan routes it is to have.
    plans_sent: bool,
}

/// How an idle machine goes to sleep: the state, the ledger event and
/// the machine status it ends up with.
struct Sleep {
    state: VmState,
    event: VmEvent,
    status: MachineStatus,
}

impl Sleep {
    fn new(hibernate: bool) -> Self {
        if hibernate {
            Self {
                state: VmState::Hibernated,
                event: VmEvent::Hibernated,
                status: MachineStatus::Hibernated,
            }
        } else {
            Self {
                state: VmState::Standby,
                event: VmEvent::Standby,
                status: MachineStatus::Standby,
            }
        }
    }
}

impl VmFleet {
    /// Wake `agent`'s machine if it sleeps, and claim it if it has no
    /// token yet, so it can take work. A node claimed already whose plan
    /// routes changed gets them first ([`Self::set_plans`]).
    ///
    /// # Errors
    ///
    /// When it has no machine, or waking or claiming fails.
    pub async fn ensure_awake(&self, agent: &str) -> CloudResult<MachineView> {
        self.ensure_awake_reported(agent, &BootReporter::none())
            .await
    }

    /// [`Self::ensure_awake`], showing a wake and a claim on `boot`; a
    /// machine that is already up shows nothing.
    ///
    /// # Errors
    ///
    /// As [`Self::ensure_awake`].
    pub async fn ensure_awake_reported(
        &self,
        agent: &str,
        boot: &BootReporter,
    ) -> CloudResult<MachineView> {
        self.ensure_awake_inner(agent, None, boot)
            .await
            .map(|(view, _)| view)
    }

    async fn ensure_awake_inner(
        &self,
        agent: &str,
        expected: Option<&MachineInfo>,
        boot: &BootReporter,
    ) -> CloudResult<(MachineView, Option<WakeRevision>)> {
        let gate = self.claim_gate(agent);
        let _one = gate.lock().await;
        let target = self.wake_target(agent)?;
        if let Some(machine) = expected {
            self.check_wake_target(machine, &target.machine)?;
        }
        if target.state == VmState::Destroying {
            return Err(CloudError::BadState {
                machine: target.machine.name,
                state: target.state.label().to_string(),
                op: "wake",
            });
        }
        if target.state.is_asleep() || matches!(target.state, VmState::Error(_)) {
            self.wake_reported(agent, &target, boot).await?;
        }
        let mut revision = None;
        if !target.claimed {
            revision = self
                .claim_reported(agent, &target.machine.name, &[], Accept::Any, boot)
                .await?;
        } else if !target.plans_sent {
            if let Err(err) = self.resend_plans(agent).await {
                tracing::warn!(%agent, error = %err, "could not send the node its owner's plan routes; it keeps the ones it has");
            }
        }
        let view = self.view(agent).ok_or_else(|| CloudError::NotFound {
            what: "machine",
            name: target.machine.name.clone(),
        })?;
        self.check_wake_target(&target.machine, &view.machine)?;
        Ok((view, revision))
    }

    /// Reach `agent`'s machine without waking it, to pick up work already
    /// running there: claim its node when no token is held yet (a hub that
    /// just started), and nothing else. `Ok(None)` when the machine sleeps,
    /// so no work can run on it. Takes the same per-agent gate as a wake,
    /// so it never claims alongside one.
    ///
    /// # Errors
    ///
    /// When it has no machine, or claiming fails.
    pub async fn reconnect_reported(
        &self,
        agent: &str,
        boot: &BootReporter,
    ) -> CloudResult<Option<MachineView>> {
        let gate = self.claim_gate(agent);
        let _one = gate.lock().await;
        let target = self.wake_target(agent)?;
        if target.state == VmState::Destroying {
            return Err(CloudError::BadState {
                machine: target.machine.name,
                state: target.state.label().to_string(),
                op: "reconnect",
            });
        }
        if target.state.is_asleep() || matches!(target.state, VmState::Error(_)) {
            return Ok(None);
        }
        if !target.claimed {
            self.claim_reported(agent, &target.machine.name, &[], Accept::Any, boot)
                .await?;
        }
        Ok(self.view(agent))
    }

    fn wake_target(&self, agent: &str) -> CloudResult<WakeTarget> {
        let machines = self.machines.lock();
        let entry = machines.get(agent).ok_or_else(|| CloudError::NotFound {
            what: "machine",
            name: agent.to_string(),
        })?;
        Ok(WakeTarget {
            machine: entry.machine.clone(),
            state: entry.state.clone(),
            ledger: entry.ledger.clone(),
            claimed: entry.node_token.is_some()
                && entry
                    .claimed_at
                    .is_some_and(|at| at.elapsed() < RECLAIM_AFTER),
            plans_sent: entry.plans_sent,
        })
    }

    pub(super) fn set_state(&self, agent: &str, state: VmState) {
        if let Some(entry) = self.machines.lock().get_mut(agent) {
            entry.state = state;
        }
    }

    /// Mark work in flight on `agent`'s machine; it can't sleep until
    /// the returned guard drops.
    #[must_use]
    pub fn begin_work(self: &Arc<Self>, agent: &str) -> WorkGuard {
        if let Some(entry) = self.machines.lock().get_mut(agent) {
            entry.busy += 1;
            // A pending task can reserve the machine before its wake or
            // claim succeeds. Dropping that guard must not manufacture Ready.
            if self.provider.managed_bootstrap().is_none()
                || (entry.state.is_awake() && entry.node_token.is_some())
            {
                entry.state = VmState::Busy;
            }
        }
        WorkGuard {
            fleet: Arc::clone(self),
            agent: agent.to_string(),
        }
    }

    pub(super) fn end_work(&self, agent: &str) {
        if let Some(entry) = self.machines.lock().get_mut(agent) {
            entry.busy = entry.busy.saturating_sub(1);
            if entry.busy == 0 {
                entry.idle_since = Instant::now();
                if entry.state == VmState::Busy {
                    entry.state = VmState::Ready;
                }
            }
        }
    }

    /// Claim again every awake, idle machine whose claim is older than
    /// [`RECLAIM_AFTER`], before its node token runs out; returns the
    /// agents claimed. A busy machine is claimed at its next wake instead,
    /// so no call under way loses its token.
    pub async fn reclaim_stale(&self) -> Vec<String> {
        let stale: Vec<String> = {
            let machines = self.machines.lock();
            machines
                .iter()
                .filter(|(_, entry)| {
                    entry.busy == 0
                        && entry.state == VmState::Ready
                        && entry.node_token.is_some()
                        && entry
                            .claimed_at
                            .is_none_or(|at| at.elapsed() >= RECLAIM_AFTER)
                })
                .map(|(agent, _)| agent.clone())
                .collect()
        };
        let mut claimed = Vec::new();
        for agent in stale {
            match self.reconnect_reported(&agent, &BootReporter::none()).await {
                Ok(_) => claimed.push(agent),
                Err(error) => {
                    tracing::warn!(%agent, %error, "could not renew a node's claim; it is claimed at its next wake");
                }
            }
        }
        claimed
    }

    /// Reset `agent`'s idle clock (mail arrived, the user looked at it).
    pub fn touch(&self, agent: &str) {
        if let Some(entry) = self.machines.lock().get_mut(agent) {
            entry.idle_since = Instant::now();
        }
    }

    /// Put idle machines to sleep. Returns the agents whose machines
    /// went to sleep. Call it every few seconds.
    pub async fn tick(&self) -> Vec<String> {
        let mut slept = Vec::new();
        for due in self.idle_machines() {
            if self.sleep_idle(&due).await {
                slept.push(due.agent);
            }
        }
        slept
    }

    /// How `entry` should sleep now, if it should: `Some(true)` to
    /// hibernate, `Some(false)` for standby.
    fn sleep_due(&self, entry: &Entry, now: Instant) -> Option<bool> {
        if entry.busy > 0 {
            return None;
        }
        let idle = now.saturating_duration_since(entry.idle_since);
        // A node that never became ready is still a powered, billable VM.
        let unclaimed = entry.awaiting_wake_claim
            && entry.state == VmState::Claiming
            && entry.machine.status == MachineStatus::Running;
        let hibernate = !self.settings.idle_hibernate.is_zero()
            && (matches!(entry.state, VmState::Ready | VmState::Standby) || unclaimed)
            && idle >= self.settings.idle_hibernate;
        let standby = !self.settings.idle_standby.is_zero()
            && entry.state == VmState::Ready
            && idle >= self.settings.idle_standby
            && !hibernate;
        (hibernate || standby).then_some(hibernate)
    }

    /// The machines idle long enough to sleep now. Nothing changes until
    /// [`Self::sleep_idle`], so the caller can save what they hold first.
    #[must_use]
    pub fn idle_machines(&self) -> Vec<IdleMachine> {
        let now = Instant::now();
        let machines = self.machines.lock();
        let mut due: Vec<IdleMachine> = machines
            .iter()
            .filter_map(|(agent, entry)| {
                self.sleep_due(entry, now).map(|hibernate| IdleMachine {
                    agent: agent.clone(),
                    hibernate,
                    awake: entry.state == VmState::Ready,
                })
            })
            .collect();
        due.sort_by(|a, b| a.agent.cmp(&b.agent));
        due
    }

    /// Put `due` to sleep, unless it is no longer idle (work came in
    /// since [`Self::idle_machines`] listed it). Returns whether it went
    /// to sleep.
    pub async fn sleep_idle(&self, due: &IdleMachine) -> bool {
        let gate = self.claim_gate(&due.agent);
        let Ok(_guard) = gate.try_lock() else {
            return false;
        };
        let Some((machine, ledger)) = self.still_idle(due) else {
            return false;
        };
        let result = if due.hibernate {
            self.provider.hibernate(&machine.name).await
        } else {
            self.provider.standby(&machine.name).await
        };
        match result {
            Ok(()) => {
                self.mark_asleep(&due.agent, &machine, &ledger, Sleep::new(due.hibernate));
                true
            }
            Err(err) => {
                tracing::warn!(machine = %machine.name, error = %err, "could not put an idle machine to sleep");
                false
            }
        }
    }

    /// `due`'s machine and ledger, if it is still due to sleep the way
    /// it was listed.
    fn still_idle(&self, due: &IdleMachine) -> Option<(MachineInfo, String)> {
        let machines = self.machines.lock();
        let entry = machines.get(&due.agent)?;
        if self.sleep_due(entry, Instant::now()) != Some(due.hibernate) {
            return None;
        }
        Some((entry.machine.clone(), entry.ledger.clone()))
    }

    /// Record that `agent`'s `machine` went to sleep as `sleep` says.
    fn mark_asleep(&self, agent: &str, machine: &MachineInfo, ledger: &str, sleep: Sleep) {
        let mut info = machine.clone();
        info.status = sleep.status.clone();
        self.row(
            ledger,
            &VmPayload {
                reason: Some("idle".into()),
                ..Self::base_row(sleep.event, &info)
            },
        );
        if let Some(entry) = self.machines.lock().get_mut(agent) {
            // Work may have started while the call ran.
            if entry.busy == 0 {
                if sleep.state == VmState::Hibernated && self.provider.managed_bootstrap().is_some()
                {
                    Self::forget_managed_claim(entry);
                }
                entry.state = sleep.state;
                entry.machine.status = sleep.status;
            }
        }
    }

    /// Re-read every machine from boxd: notice machines woken by a peer
    /// or by boxd's timers, and drop machines that are gone. Returns the
    /// agents whose machine woke up without the fleet waking it (their
    /// sockets must be reopened).
    pub async fn poll(&self) -> Vec<String> {
        let snapshot: Vec<(String, String, VmState, String)> = self
            .machines
            .lock()
            .iter()
            .map(|(agent, e)| {
                (
                    agent.clone(),
                    e.machine.name.clone(),
                    e.state.clone(),
                    e.ledger.clone(),
                )
            })
            .collect();
        let mut woke = Vec::new();
        for (agent, name, state, ledger) in snapshot {
            match self.provider.get(&name).await {
                Ok(Some(info)) => {
                    if self.note_seen(&agent, &state, info) {
                        woke.push(agent.clone());
                    }
                }
                Ok(None) if state != VmState::Destroying => self.note_gone(&agent, &ledger),
                Ok(None) => {}
                Err(err) => tracing::debug!(machine = %name, error = %err, "machine poll failed"),
            }
        }
        woke
    }

    /// Take in boxd's `info` on `agent`'s machine, which the fleet had
    /// in state `was`. Returns whether it woke up without the fleet
    /// waking it.
    fn note_seen(&self, agent: &str, was: &VmState, mut info: MachineInfo) -> bool {
        use crate::managed::model::{revision, same_allocation, REVISION};
        let mut machines = self.machines.lock();
        let Some(entry) = machines.get_mut(agent) else {
            return false;
        };
        // A stale sleep report must not discard a newly issued token.
        if entry.state != *was && Self::same_claim_target(&entry.machine, &info) {
            return false;
        }
        let managed = self.provider.managed_bootstrap().is_some();
        if managed {
            Self::check_polled_claim(entry, &info);
        }
        // A poll started before a selection may finish after it.
        if entry.machine.labels.contains_key(REVISION) && same_allocation(&entry.machine, &info) {
            if let (Ok(old), Ok(new)) = (revision(&entry.machine), revision(&info)) {
                if new < old {
                    info.labels.insert(REVISION.into(), old.to_string());
                }
            }
        }
        entry.seen_ms = now_ms();
        let mut woke = false;
        match (was, &info.status) {
            (VmState::Standby | VmState::Hibernated, MachineStatus::Running) => {
                entry.state = if entry.node_token.is_none() && managed {
                    VmState::Claiming
                } else {
                    VmState::Ready
                };
                entry.idle_since = Instant::now();
                woke = true;
            }
            (
                VmState::Ready | VmState::Claiming,
                MachineStatus::Hibernated | MachineStatus::Stopped,
            ) => {
                entry.state = VmState::Hibernated;
            }
            (VmState::Ready | VmState::Claiming, MachineStatus::Standby) => {
                entry.state = VmState::Standby;
            }
            _ => {}
        }
        entry.machine = info;
        woke
    }

    /// Drop `agent`'s machine, gone from boxd, with an `error` row.
    fn note_gone(&self, agent: &str, ledger: &str) {
        if let Some(entry) = self.machines.lock().remove(agent) {
            self.row(
                ledger,
                &VmPayload {
                    reason: Some("machine disappeared".into()),
                    ..Self::base_row(VmEvent::Error, &entry.machine)
                },
            );
        }
    }
}

/// A machine idle long enough to sleep ([`VmFleet::idle_machines`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdleMachine {
    /// Agent, hex.
    pub agent: String,
    /// Hibernate rather than stand by.
    pub hibernate: bool,
    /// Awake now: what it wrote since its last copy is still only on it.
    pub awake: bool,
}

/// Keeps a machine awake while work runs on it.
pub struct WorkGuard {
    pub(super) fleet: Arc<VmFleet>,
    pub(super) agent: String,
}

impl Drop for WorkGuard {
    fn drop(&mut self) {
        self.fleet.end_work(&self.agent);
    }
}
