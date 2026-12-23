//! Explicit offline handback: retain the VM and fence its local replicas.
use super::{io, CloudHub, PlacementFile};
use crate::{CloudError, CloudResult};
use aura_core_types::{AgentId, Placement};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub(super) struct Replicas {
    pub(super) gates: parking_lot::Mutex<
        std::collections::HashMap<AgentId, std::sync::Arc<tokio::sync::Mutex<()>>>,
    >,
    fallback: parking_lot::Mutex<std::collections::HashMap<AgentId, CancellationToken>>,
}

impl CloudHub {
    pub(super) fn check_offline(&self, request: &super::PlaceRequest) -> CloudResult<()> {
        if let Some(placed) = self.placements.lock().offline.get(&request.agent.to_hex()) {
            return Err(CloudError::AlreadyHasMachine {
                agent: request.name.clone(),
                machine: placed.machine.clone(),
            });
        }
        Ok(())
    }

    pub(super) fn write_placements(&self, placements: &PlacementFile) -> CloudResult<()> {
        let path = self.home.join("placements.json");
        let tmp = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(placements)
            .map_err(|err| CloudError::io("encode placements", std::io::Error::other(err)))?;
        std::fs::write(&tmp, bytes)
            .and_then(|()| std::fs::rename(&tmp, &path))
            .map_err(io("save placements"))
    }

    pub(super) fn fallback_token(&self, agent: AgentId) -> CancellationToken {
        let hex = agent.to_hex();
        let offline = self
            .placements
            .lock()
            .offline
            .iter()
            .any(|(root, placed)| root == &hex || placed.children.contains(&hex));
        let token = self
            .replicas
            .fallback
            .lock()
            .entry(agent)
            .or_default()
            .clone();
        if offline {
            token.cancel();
        }
        token
    }

    pub(super) async fn while_cloud<T>(
        &self,
        agent: AgentId,
        work: impl std::future::Future<Output = CloudResult<T>>,
    ) -> CloudResult<T> {
        let local = self.fallback_token(agent);
        tokio::select! {
            biased;
            () = local.cancelled() => Err(CloudError::NotFound {
                what: "active cloud placement",
                name: agent.to_hex(),
            }),
            result = work => result,
        }
    }

    /// Use the copies already on this computer, without a cloud call.
    /// The caller must explicitly accept that the remote machine may still
    /// run and contain newer work. Its full placement is retained for
    /// recovery, excluded from adoption and orphan deletion on restart.
    /// Returns every agent whose record was on this machine.
    ///
    /// # Errors
    /// The local placement file could not be saved. Nothing runs locally
    /// until this succeeds.
    pub async fn use_local_copy(&self, agent: AgentId) -> CloudResult<Vec<AgentId>> {
        // Explicit handback may abandon an unfinished turn, but must not
        // race another placement transfer for the same machine.
        let _transfer = self.lock_transfer(agent)?;
        let hex = agent.to_hex();
        let Some(placed) = self.placements.lock().agents.get(&hex).cloned() else {
            return Ok(Vec::new());
        };
        let mut members = vec![agent];
        members.extend(
            placed
                .children
                .iter()
                .filter_map(|child| AgentId::from_hex(child).ok()),
        );
        for member in &members {
            self.fallback_token(*member).cancel();
        }
        // Cancel outstanding reads, then wait out any local copy already
        // being committed. Old remote replies can never overwrite local work.
        let mut copies = Vec::new();
        for member in &members {
            copies.push(self.copy_gate(*member).lock_owned().await);
        }
        {
            let mut placements = self.placements.lock();
            let mut next = placements.clone();
            next.agents.remove(&hex);
            next.archives.remove(&hex);
            next.allocations.remove(&hex);
            next.projects
                .insert(placed.project.clone(), Placement::Local);
            next.offline.insert(hex.clone(), placed.clone());
            super::store::record_placement(
                &self.ledger,
                &crate::names::machine_ledger(&placed.zns),
                &aura_core_types::PlacementPayload::new(
                    Placement::Cloud,
                    Placement::Local,
                    Some(placed.machine.clone()),
                ),
            )?;
            self.write_placements(&next)?;
            *placements = next;
        }
        self.clear_runtime_placement(&hex, &placed.project);
        self.fleet.detach(&hex);
        Ok(members)
    }

    /// Machines retained after an offline handback. No provider lookup.
    #[must_use]
    pub fn offline_machines(&self, agent: AgentId) -> Vec<crate::fleet::KeptMachine> {
        self.placements
            .lock()
            .offline
            .get(&agent.to_hex())
            .map(|placed| crate::fleet::KeptMachine {
                name: placed.machine.clone(),
                was: placed.machine.clone(),
                agent: agent.to_hex(),
                until_ms: 0,
            })
            .into_iter()
            .collect()
    }
}
