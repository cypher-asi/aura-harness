//! Destroying machines: one agent's, and those no agent owns.

use crate::error::{CloudError, CloudResult};
use crate::names::{self, LABEL_AGENT, LABEL_ROLE, ROLE_AGENT};
use crate::provider::MachineInfo;
use aura_core_types::{VmEvent, VmPayload};
use std::collections::HashSet;

use super::{VmFleet, VmState};

/// Identity pinned by the verified archive, never inferred from inventory.
pub(crate) struct ArchiveSource<'a> {
    pub agent: &'a str,
    pub generation: &'a str,
    pub name: &'a str,
    pub owner_tag: &'a str,
}

impl ArchiveSource<'_> {
    fn candidate(&self, m: &MachineInfo, install: &str) -> bool {
        [
            (LABEL_AGENT, self.agent),
            (LABEL_ROLE, ROLE_AGENT),
            (names::LABEL_INSTALL, install),
            ("aura.generation", self.generation),
        ]
        .iter()
        .all(|&(key, value)| m.labels.get(key).map(String::as_str) == Some(value))
    }

    fn matches(&self, m: &MachineInfo, install: &str) -> bool {
        self.candidate(m, install)
            && m.name == self.name
            && m.labels.get(names::LABEL_OWNER).map(String::as_str) == Some(self.owner_tag)
    }
}

impl VmFleet {
    /// Stop managing a machine without contacting or destroying it.
    pub(crate) fn detach(&self, agent: &str) {
        self.machines.lock().remove(agent);
    }

    /// Destroy `agent`'s machine for `reason` and write its `destroyed`
    /// row. Returns the machine id, for [`Self::settle_usage`].
    ///
    /// # Errors
    ///
    /// When boxd refuses the destroy (the machine is kept and listed).
    pub async fn destroy(&self, agent: &str, reason: &str) -> CloudResult<Option<String>> {
        let Some((machine, ledger, usage)) = self.machines.lock().get_mut(agent).map(|entry| {
            entry.state = VmState::Destroying;
            (
                entry.machine.clone(),
                entry.ledger.clone(),
                entry.usage.clone(),
            )
        }) else {
            return Ok(None);
        };
        if let Err(err) = self.provider.destroy(&machine.name).await {
            self.set_state(agent, VmState::Error(err.to_string()));
            return Err(err);
        }
        self.machines.lock().remove(agent);
        self.row(
            &ledger,
            &VmPayload {
                reason: Some(reason.to_string()),
                usage: usage.as_ref().map(|u| u.usage),
                currency: usage.map(|u| u.currency),
                ..Self::base_row(VmEvent::Destroyed, &machine)
            },
        );
        Ok(Some(machine.id))
    }

    /// End the managed source after the caller has verified its archive copy.
    /// The provider, not the local inventory, must acknowledge this generation.
    pub(crate) async fn end_archive(&self, source: &ArchiveSource<'_>) -> CloudResult<()> {
        self.verify_archive(source).await?;
        let agent = source.agent;
        self.provider
            .cancel_generation(source.name, source.generation)
            .await?;
        let entry = {
            let mut machines = self.machines.lock();
            let std::collections::hash_map::Entry::Occupied(entry) = machines.entry(agent.into())
            else {
                return Ok(());
            };
            // Do not let the caller forget a replacement adopted during the RPC.
            if !source.matches(&entry.get().machine, self.install()) {
                return Err(CloudError::InvalidResponse {
                    op: "archive",
                    message: "local allocation changed during cancellation".into(),
                });
            }
            entry.remove()
        };
        self.row(
            &entry.ledger,
            &VmPayload {
                reason: Some("archived".into()),
                usage: entry.usage.as_ref().map(|u| u.usage),
                currency: entry.usage.map(|u| u.currency),
                ..Self::base_row(VmEvent::Destroyed, &entry.machine)
            },
        );
        self.settle_archived_usage(entry.machine.id, entry.machine.name, entry.ledger);
        Ok(())
    }

    /// Even after restart, require one candidate and the exact recorded name
    /// and owner. Filtering by owner or name first could hide a second claim
    /// to the same generation. Missing or conflicting proof retains the VM.
    async fn verify_archive(&self, source: &ArchiveSource<'_>) -> CloudResult<()> {
        let unverified = || CloudError::InvalidResponse {
            op: "archive",
            message: format!(
                "cannot identify the verified managed generation for {}",
                source.agent
            ),
        };
        if source.agent.is_empty()
            || source.name.is_empty()
            || source.owner_tag.is_empty()
            || !crate::build_cache::is_sha256(source.generation)
        {
            return Err(unverified());
        }
        let install = self.install();
        let listed = self
            .provider
            .list(&[names::install_selector(install)])
            .await?;
        let mut found = listed
            .iter()
            .filter(|m| m.name == source.name || source.candidate(m, install));
        if !source.matches(found.next().ok_or_else(unverified)?, install)
            || found.next().is_some()
            || self
                .machines
                .lock()
                .get(source.agent)
                .is_some_and(|entry| !source.matches(&entry.machine, install))
        {
            return Err(unverified());
        }
        Ok(())
    }

    /// Never infer the claim from the agent's current entry. Recheck under the
    /// map lock after the RPC, including on error, so a replacement inherits
    /// neither a stale failure nor a destroyed ledger row.
    pub(crate) async fn cancel_claim(
        &self,
        agent: &str,
        original: &MachineInfo,
        reason: &str,
    ) -> CloudResult<Option<String>> {
        let managed = self
            .provider
            .managed_bootstrap()
            .ok_or_else(|| CloudError::BadState {
                machine: original.name.clone(),
                state: "not a managed provider".into(),
                op: "cancel",
            })?;
        let matches = |machine: &MachineInfo| {
            machine.name == original.name
                && original
                    .labels
                    .get("aura.generation")
                    .is_some_and(|generation| {
                        machine.labels.get("aura.generation") == Some(generation)
                    })
        };
        if !self
            .machines
            .lock()
            .get(agent)
            .is_some_and(|entry| matches(&entry.machine))
        {
            return Ok(None);
        }
        let result = managed.cancel(original).await;
        let mut machines = self.machines.lock();
        let Some(entry) = machines
            .get_mut(agent)
            .filter(|entry| matches(&entry.machine))
        else {
            return result.map(|()| None);
        };
        if let Err(error) = result {
            entry.state = VmState::Error(error.to_string());
            return Err(error);
        }
        let ledger = entry.ledger.clone();
        machines.remove(agent);
        drop(machines);
        self.row(
            &ledger,
            &VmPayload {
                reason: Some(reason.into()),
                ..Self::base_row(VmEvent::Destroyed, original)
            },
        );
        Ok(Some(original.id.clone()))
    }

    /// The install this fleet's machines are labeled with.
    pub(crate) fn install(&self) -> &str {
        &self.settings.install
    }

    /// The name of a machine of this install boxd lists for `agent`, if
    /// any: one already made for it.
    ///
    /// # Errors
    ///
    /// When the machines can't be listed.
    pub async fn machine_listed_for(&self, agent: &str) -> CloudResult<Option<String>> {
        let selector = names::install_selector(&self.settings.install);
        let machines = self.provider.list(&[selector]).await?;
        Ok(machines
            .into_iter()
            .find(|machine| {
                machine.labels.get(LABEL_ROLE).map(String::as_str) == Some(ROLE_AGENT)
                    && machine.labels.get(LABEL_AGENT).map(String::as_str) == Some(agent)
            })
            .map(|machine| machine.name))
    }

    /// Destroy machines of this install whose agent is not in `keep`
    /// (archived, removed or unknown agents). Returns their names.
    ///
    /// # Errors
    ///
    /// When the machines can't be listed.
    pub async fn sweep_orphans(&self, keep: &HashSet<String>) -> CloudResult<Vec<String>> {
        // Local placements are not an authoritative inventory of account slots.
        if self.provider.managed_bootstrap().is_some() {
            return Ok(Vec::new());
        }
        let selector = names::install_selector(&self.settings.install);
        let machines = self.provider.list(&[selector]).await?;
        let mut destroyed = Vec::new();
        for machine in machines {
            if machine.labels.get(LABEL_ROLE).map(String::as_str) != Some(ROLE_AGENT) {
                // Builders delete themselves (delete-after); the hub's own
                // machine (`aura.role=hub`) and kept ones are never swept.
                continue;
            }
            let agent = machine.labels.get(LABEL_AGENT).cloned().unwrap_or_default();
            if keep.contains(&agent) {
                continue;
            }
            match self.provider.destroy(&machine.name).await {
                Ok(()) => {
                    tracing::info!(machine = %machine.name, agent = %agent, "destroyed an orphaned cloud machine");
                    destroyed.push(machine.name);
                }
                Err(err) => {
                    tracing::warn!(machine = %machine.name, error = %err, "could not destroy an orphaned machine");
                }
            }
        }
        Ok(destroyed)
    }
}
