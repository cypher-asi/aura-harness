//! Which launched machines still need the first-turn model check
//! (`docs/cloud-boot/phases.md`, "First turn"). A launch proves the
//! machine, its workspace and a command run in it, not that the model
//! answers: the hub checks that once, at the agent's first turn on a
//! machine this provider launched in this run of the app.
//!
//! # Invariants
//!
//! - Only a machine of this run's launch, at that launch's generation, is
//!   ever checked; a machine from an earlier run has no launch here and is
//!   not.
//! - A passed check is never run again for that launch; a failed one is
//!   not recorded, so the next turn checks again.

use super::super::bootstrap::GENERATION;
use super::super::ManagedProvider;
use crate::provider::MachineInfo;

impl ManagedProvider {
    /// Whether `machine`'s next turn must check model access first.
    pub(crate) fn needs_model_check(&self, machine: &MachineInfo) -> bool {
        self.launched
            .lock()
            .get(&machine.name)
            .is_some_and(|launched| {
                !launched.model_checked
                    && machine.labels.get(GENERATION) == Some(&launched.generation)
            })
    }

    /// Record that `machine`'s first turn reached the model.
    pub(crate) fn passed_model_check(&self, machine: &MachineInfo) {
        let mut launched = self.launched.lock();
        if let Some(launch) = launched
            .get_mut(&machine.name)
            .filter(|launch| machine.labels.get(GENERATION) == Some(&launch.generation))
        {
            launch.model_checked = true;
        }
    }
}
