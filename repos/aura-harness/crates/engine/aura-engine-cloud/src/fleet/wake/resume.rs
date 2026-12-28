//! Resume one saved machine. A power acknowledgement alone cannot yield
//! a ready managed slot. The server must accept a claim for the same slot.

use super::{MachineInfo, MachineStatus, MachineView, VmFleet, VmState, WakeTarget, WorkGuard};
use crate::boot::{BootReporter, BootStage};
use crate::boxd::CALL_TIMEOUT;
use crate::error::{CloudError, CloudResult};
use aura_core_types::{VmEvent, VmPayload};
use std::sync::Arc;
use std::time::Instant;

fn changed() -> CloudError {
    CloudError::InvalidResponse {
        op: "wake",
        message: "the saved cloud machine changed while waking".into(),
    }
}

/// Release the transitional state even if the waiting move is cancelled.
/// Only undo our own mark, never a poll's replacement or a teardown.
struct WakeGuard<'a> {
    fleet: &'a VmFleet,
    agent: &'a str,
    target: &'a WakeTarget,
}

impl Drop for WakeGuard<'_> {
    fn drop(&mut self) {
        let mut machines = self.fleet.machines.lock();
        let Some(entry) = machines.get_mut(self.agent) else {
            return;
        };
        if entry.state == VmState::Waking
            && self
                .fleet
                .check_wake_target(&self.target.machine, &entry.machine)
                .is_ok()
        {
            entry.state = self.target.state.clone();
        }
    }
}

impl VmFleet {
    /// Join an already dispatched idle sleep, then keep this allocation
    /// awake through model selection. Unlike begin_work, preserve the actual
    /// power and claim state so wake_for_model still performs both checks.
    pub(crate) async fn hold_for_model(
        self: &Arc<Self>,
        before: &MachineView,
    ) -> CloudResult<WorkGuard> {
        let gate = self.claim_gate(&before.agent);
        let _one = gate.lock().await;
        let mut machines = self.machines.lock();
        let entry = machines
            .get_mut(&before.agent)
            .filter(|entry| entry.state != VmState::Destroying && entry.owner == before.owner)
            .ok_or_else(changed)?;
        self.check_wake_target(&before.machine, &entry.machine)?;
        entry.busy += 1;
        Ok(WorkGuard {
            agent: before.agent.clone(),
            fleet: Arc::clone(self),
        })
    }

    /// Join a wake for this exact placement, including when a concurrent
    /// request was already waiting at the per-agent gate.
    pub(crate) async fn ensure_awake_pinned(
        &self,
        agent: &str,
        expected: &MachineInfo,
        boot: &BootReporter,
    ) -> CloudResult<MachineView> {
        self.ensure_awake_inner(agent, Some(expected), boot)
            .await
            .map(|(view, _)| view)
    }

    /// Take a newer revision only from this wake's authenticated claim, not
    /// from an unrelated selection or poll that raced the waiting request.
    pub(crate) async fn wake_for_model(&self, before: &MachineView) -> CloudResult<u64> {
        let expected = crate::managed::model::revision(&before.machine)?;
        let (_, update) = self
            .ensure_awake_inner(&before.agent, Some(&before.machine), &BootReporter::none())
            .await?;
        Ok(update
            .filter(|change| change.before == expected)
            .map_or(expected, |change| change.after))
    }

    pub(super) fn check_wake_target(
        &self,
        expected: &MachineInfo,
        current: &MachineInfo,
    ) -> CloudResult<()> {
        if expected.id != current.id
            || expected.name != current.name
            || (self.provider.managed_bootstrap().is_some()
                && !Self::same_claim_target(expected, current))
        {
            return Err(changed());
        }
        Ok(())
    }

    fn mark_waking(&self, agent: &str, machine: &MachineInfo) -> CloudResult<()> {
        let mut machines = self.machines.lock();
        let entry = machines
            .get_mut(agent)
            .filter(|entry| entry.state != VmState::Destroying)
            .ok_or_else(changed)?;
        self.check_wake_target(machine, &entry.machine)?;
        entry.state = VmState::Waking;
        Ok(())
    }

    fn finish_wake(&self, agent: &str, target: &WakeTarget) -> CloudResult<()> {
        let mut machines = self.machines.lock();
        let entry = machines
            .get_mut(agent)
            .filter(|entry| entry.state == VmState::Waking)
            .ok_or_else(changed)?;
        self.check_wake_target(&target.machine, &entry.machine)?;
        entry.machine.status = MachineStatus::Running;
        entry.awaiting_wake_claim = !target.claimed && self.provider.managed_bootstrap().is_some();
        entry.state = if target.claimed {
            VmState::Ready
        } else {
            VmState::Claiming
        };
        entry.idle_since = Instant::now();
        Ok(())
    }

    /// Wake `agent`'s sleeping machine as the [`BootStage::Wake`] stage,
    /// recording how long it took.
    pub(super) async fn wake_reported(
        &self,
        agent: &str,
        target: &WakeTarget,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        let WakeTarget {
            machine,
            state,
            ledger,
            ..
        } = target;
        boot.fact("machine", machine.name.clone());
        boot.fact("woke from", state.label().to_string());
        self.mark_waking(agent, machine)?;
        let _guard = WakeGuard {
            fleet: self,
            agent,
            target,
        };
        let started = Instant::now();
        boot.run(
            BootStage::Wake,
            boot.wait(
                BootStage::Wake,
                format!("boxd is waking {} from {}", machine.name, state.label()),
                Some(CALL_TIMEOUT),
                async {
                    self.provider.wake(&machine.name).await?;
                    // Unclaimed slots wait under the claim gate in claim_managed.
                    if target.claimed {
                        if let Some(api) = self.provider.managed_bootstrap() {
                            api.wait_for_node(machine).await?;
                        }
                    }
                    Ok::<_, CloudError>(())
                },
            ),
        )
        .await?;
        let boot_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        boot.fact("wake time", format!("{boot_ms} ms"));
        let mut info = machine.clone();
        info.status = MachineStatus::Running;
        self.finish_wake(agent, target)?;
        self.row(
            ledger,
            &VmPayload {
                boot_ms: Some(boot_ms),
                ..Self::base_row(VmEvent::Woke, &info)
            },
        );
        Ok(())
    }
}
