//! The fleet's half of a launch's register phase: writing a launched
//! machine's entry and its rows. What may be written is the launch's rule
//! (`managed/launch/register.rs`); the fleet stays the only writer.

use std::time::Instant;

use aura_core_types::VmEvent;

use super::{MachineView, ProvisionRequest, VmFleet, VmState};
use crate::error::{CloudError, CloudResult};
use crate::managed::launch::register;
use crate::names;
use crate::provider::BootstrappedAgent;

impl VmFleet {
    /// Keep `launched`'s machine as `request`'s agent's: Ready, claimed
    /// with the launch's node token, with its `created` and `claimed`
    /// rows. An entry already recorded for the same instance is returned
    /// as it is, and nothing is written again.
    ///
    /// # Errors
    /// `HUB_STATE_CONFLICT` ([`CloudError::Launch`]) when the agent's
    /// entry records another machine; nothing changes then.
    pub(crate) fn register_launched(
        &self,
        request: &ProvisionRequest,
        launched: BootstrappedAgent,
    ) -> CloudResult<MachineView> {
        let ledger = names::machine_ledger(&request.agent_zns);
        let mut machines = self.machines.lock();
        if let Some(entry) = machines.get(&request.agent) {
            register::admit(&request.agent, &entry.machine, &launched.machine)
                .map_err(|failure| CloudError::Launch(Box::new(failure)))?;
            return Ok(self.entry_view(&request.agent, entry));
        }
        let machine = launched.machine.clone();
        let mut entry = Self::claiming_entry(request, &machine, &ledger);
        entry.plans_sent = true;
        entry.node_token = Some(launched.node_token);
        entry.claimed_at = Some(Instant::now());
        entry.node_protocol = launched.claimed.protocol;
        entry.node_tools = launched.claimed.tools;
        entry.node_features = launched.claimed.features;
        entry.node_build = launched.claimed.build;
        entry.state = VmState::Ready;
        let view = self.entry_view(&request.agent, &entry);
        machines.insert(request.agent.clone(), entry);
        drop(machines);
        self.created_row(&request.origin, &machine, &ledger);
        self.row(&ledger, &Self::base_row(VmEvent::Claimed, &machine));
        Ok(view)
    }
}
