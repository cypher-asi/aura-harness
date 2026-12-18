//! The first-turn model check (`docs/cloud-boot/phases.md`, "First turn").
//!
//! A launch ends once the machine holds the agent's workspace and has run
//! a command in it; it does not prove the model answers. Before the first
//! turn on a machine launched in this run, the hub runs the disposable
//! model task (`task.rs`) with the turn's model, showing "Checking model
//! access".
//!
//! # Failure modes
//!
//! A model failure is `MODEL_ACCESS` (phase `first_turn`) naming the reason;
//! sign in again for a denial, retry for the rest. The prompt is not sent,
//! the turn fails with that message, and the VM is kept: nothing is
//! cancelled or destroyed. The next turn checks again.

mod task;

use aura_config::BoxdToken;
use aura_core_types::AgentId;
use tokio::sync::mpsc;

use super::RemoteEvent;
use crate::hub::node_client::NodeClient;
use crate::hub::request::TurnAsk;
use crate::hub::CloudHub;
use crate::managed::ManagedProvider;
use crate::provider::MachineInfo;
use crate::CloudResult;

/// What a turn's stream says while its model is checked.
pub const CHECKING: &str = "Checking model access";

impl CloudHub {
    /// [`Self::check_first_turn`] for `ask`, before its prompt is sent:
    /// `false`, with the turn failed on `tx` with the check's message, when
    /// the check failed.
    pub(crate) async fn passes_first_turn(
        &self,
        node: &NodeClient,
        agent: AgentId,
        ask: &TurnAsk,
        tx: &mpsc::Sender<RemoteEvent>,
    ) -> bool {
        let model = ask.model.as_deref();
        let Err(error) = self.check_first_turn(node, agent, model, tx).await else {
            return true;
        };
        let _ = tx.send(RemoteEvent::Failed(error.to_string())).await;
        false
    }

    /// Check `model` on `agent`'s `node` before its first turn there, when
    /// its machine was launched in this run and not yet checked.
    ///
    /// # Errors
    /// `MODEL_ACCESS` ([`crate::CloudError::Launch`]) when the model could
    /// not be reached; the node's or the API's error otherwise.
    pub(crate) async fn check_first_turn(
        &self,
        node: &NodeClient,
        agent: AgentId,
        model: Option<&str>,
        tx: &mpsc::Sender<RemoteEvent>,
    ) -> CloudResult<()> {
        let Some(managed) = self.managed.as_ref() else {
            return Ok(());
        };
        let Some(view) = self.fleet.view(&agent.to_hex()) else {
            return Ok(());
        };
        if !managed.needs_model_check(&view.machine) {
            return Ok(());
        }
        let _ = tx.send(RemoteEvent::Status(CHECKING.into())).await;
        let gateway = gateway_grant(managed, &view.machine, model).await?;
        task::verify(node, model, gateway.as_ref(), task::RUN_LIMIT).await?;
        managed.passed_model_check(&view.machine);
        Ok(())
    }
}

/// A grant of its own for the check's trigger, for a Gateway model only: a
/// plan model runs on the plan the turn's authorization renewed.
async fn gateway_grant(
    managed: &ManagedProvider,
    machine: &MachineInfo,
    model: Option<&str>,
) -> CloudResult<Option<BoxdToken>> {
    let Some(model) = model else {
        return Ok(None);
    };
    if crate::managed::model::plan_for(model)?.is_some() {
        return Ok(None);
    }
    managed.gateway(machine).await.map(Some)
}
