//! Recalling an agent whose machine boxd's proxy can't reach.
//!
//! A recall first seals the agent on its node through the node's domain,
//! behind boxd's proxy, which retries the calls the proxy couldn't
//! deliver ([`super::node_client`]). When that still fails, the node may
//! be fine and only the proxy broken: the recall goes on over boxd's exec
//! API, which reaches the machine without the proxy
//! ([`NodeClient::over_exec`]), and copies everything home the same way.
//!
//! When no route reaches the machine, the recall stops with
//! [`CloudError::Unreachable`], naming what a move without the copy
//! loses, and nothing is destroyed. [`CloudHub::recall_anyway`] is that
//! move, for the user to confirm: it keeps what is here already (the
//! records copied so far, the changes saved at the machine's last sleep)
//! and the commits it can still fetch, then destroys the machine and
//! makes the agent local. The agent's identity and its record are never
//! touched, so `/cloud` can place it on a fresh machine afterwards.

use aura_core_protocol::cloud::SealResponse;
use aura_core_types::{AgentId, Placement, PlacementPayload};

use super::node_client::NodeClient;
use super::store::record_placement;
use super::{CloudHub, PatchOutcome, PlacedAgent, PullOutcome};
use crate::fleet::MachineEnd;
use crate::{names, BootReporter, BootStage, CloudError, CloudResult};

impl CloudHub {
    /// Wake `agent`'s machine and seal it on its node: through boxd's
    /// proxy, else over boxd's exec API. Returns the node it was sealed
    /// on, which the rest of the recall copies from.
    ///
    /// # Errors
    ///
    /// [`CloudError::Unreachable`] when neither route reaches the node;
    /// what the node itself refused otherwise.
    pub(super) async fn seal_reaching(
        &self,
        agent: AgentId,
        placed: &PlacedAgent,
        transfer: uuid::Uuid,
        boot: &BootReporter,
    ) -> CloudResult<(NodeClient, SealResponse)> {
        let hex = agent.to_hex();
        let node = match self.awake_node(&hex, boot).await {
            Ok(node) => node,
            Err(err) => return Err(self.unreachable(agent, placed, &err.to_string())),
        };
        let proxied = match node.seal(agent, transfer).await {
            Ok(sealed) => return Ok((node, sealed)),
            Err(err @ CloudError::Node { .. }) => err,
            Err(other) => return Err(other),
        };
        tracing::warn!(agent = %hex, error = %proxied, "boxd couldn't reach the node; trying its machine directly");
        boot.log(
            BootStage::Seal,
            true,
            format!("boxd couldn't reach the node ({proxied}); asking the machine directly"),
        );
        let direct = node.over_exec(self.fleet.provider(), placed.machine.clone());
        if !direct.healthy().await {
            let why = format!("{proxied}; its node doesn't answer on the machine either");
            return Err(self.unreachable(agent, placed, &why));
        }
        match direct.seal(agent, transfer).await {
            Ok(sealed) => {
                boot.fact("route", "boxd exec (the proxy can't reach the node)");
                Ok((direct, sealed))
            }
            Err(err) => Err(self.unreachable(agent, placed, &format!("{proxied}; then {err}"))),
        }
    }

    /// The error of a recall no route got through, saying what a move
    /// without its copy loses.
    pub(super) fn unreachable(
        &self,
        agent: AgentId,
        placed: &PlacedAgent,
        why: &str,
    ) -> CloudError {
        CloudError::Unreachable {
            machine: placed.machine.clone(),
            why: why.to_string(),
            lost: self.loss(agent),
        }
    }

    /// What destroying placed `agent`'s machine without copying from it
    /// loses, and its machine; `None` for an agent not placed.
    #[must_use]
    pub fn loss_without_copy(&self, agent: AgentId) -> Option<(String, String)> {
        let machine = self
            .placements
            .lock()
            .agents
            .get(&agent.to_hex())?
            .machine
            .clone();
        Some((machine, self.loss(agent)))
    }

    fn loss(&self, agent: AgentId) -> String {
        let head = self.store.get_head_seq(agent).unwrap_or(0);
        let saved = if self.saved_patch(&agent.to_hex()).is_some() {
            " since its last sleep (the changes saved then are kept)"
        } else {
            ""
        };
        format!(
            "the uncommitted work on that machine{saved}, any commits it hasn't pushed, \
             and what it recorded after entry {head}, the last one copied here. \
             Committed work that was pushed is safe"
        )
    }

    /// Make `agent` local without copying from its machine, which no
    /// route reaches: keep the records copied so far, apply the changes
    /// saved at its last sleep, fetch what commits can still be fetched,
    /// then end the machine as `end` says: destroyed, or kept for
    /// recovery. Only for a move the user confirmed after
    /// [`CloudError::Unreachable`] said what it loses.
    ///
    /// # Errors
    ///
    /// When the move can't be written to the agent's ledger; the agent
    /// then stays placed and its machine is kept.
    pub async fn recall_anyway(
        &self,
        agent: AgentId,
        reason: &str,
        end: MachineEnd,
        boot: &BootReporter,
    ) -> CloudResult<PullOutcome> {
        let _transfer = self.begin_transfer(agent)?;
        let hex = agent.to_hex();
        let Some(placed) = self.placements.lock().agents.get(&hex).cloned() else {
            return Ok(PullOutcome::patch_only(PatchOutcome::Empty));
        };
        boot.fact("machine", placed.machine.clone());
        boot.plan(&[BootStage::PullChanges, BootStage::Destroy]);
        let outcome = boot
            .run(BootStage::PullChanges, self.salvage(&hex, &placed, boot))
            .await?;
        record_placement(
            &self.ledger,
            &names::machine_ledger(&placed.zns),
            &PlacementPayload::new(
                Placement::Cloud,
                Placement::Local,
                Some(placed.machine.clone()),
            ),
        )?;
        tracing::warn!(agent = %hex, machine = %placed.machine, %reason, "moved without a copy from its machine, as the user confirmed");
        self.destroy_recalled(&hex, &placed, (reason, end), boot)
            .await?;
        self.forget_placement(&hex, &placed.project)?;
        Ok(outcome)
    }

    /// What can be saved of `hex`'s work without its node: the changes
    /// from its last sleep and the commits boxd's exec API can still
    /// fetch.
    async fn salvage(
        &self,
        hex: &str,
        placed: &PlacedAgent,
        boot: &BootReporter,
    ) -> CloudResult<PullOutcome> {
        let why = format!("machine {} can't be reached", placed.machine);
        let patch = self.saved_or_lost(hex, placed, &why, boot).await?;
        boot.fact("changes", patch.describe());
        let commits = self.fetch_commits(hex, placed).await;
        if let Some(report) = commits.describe() {
            boot.fact("commits", report);
        }
        Ok(PullOutcome { patch, commits })
    }
}
