//! Publish a managed slot only after the server bound it to this request and
//! its node completed an authenticated task. Never retry bootstrap as create
//! or exec. The server owns quota admission and ambiguous allocations; only
//! a validated, freshly allocated slot is safe for the client to clean up.
//! A node is claimed again the way it was first claimed: by the server.

use std::sync::Arc;
use std::time::Instant;
use tracing::Instrument;

use aura_config::MachineSize;
use aura_core_types::VmEvent;

use super::provision::machine_facts;
use super::unkept::Unkept;
use super::{MachineView, ProvisionRequest, VmFleet, VmState};
use crate::boot::{BootReporter, BootStage};
use crate::error::{CloudError, CloudResult};
use crate::names;
use crate::provider::{BootstrappedAgent, MachineOrigin, ManagedBootstrap};
use aura_core_protocol::cloud::NodeClaimed;

impl VmFleet {
    fn check_managed_request(&self, request: &ProvisionRequest) -> CloudResult<()> {
        if request.origin != MachineOrigin::Fresh
            || !request.seal.is_empty()
            || !request.secrets.is_empty()
            || !request.plans.is_empty()
            || !request.vault_env.is_empty()
            || request.git.is_some()
            || request.repo_secret.is_some()
            || request.update_to.is_some()
            || self.settings.shared
            || !self.settings.isolated
            || self.settings.size != MachineSize::S2x8
        {
            return Err(CloudError::BadState {
                machine: request.name.clone(),
                state: "managed startup supports only fresh, empty, private agent slots at the roster size".into(),
                op: "bootstrap",
            });
        }
        Ok(())
    }

    pub(super) async fn provision_managed(
        &self,
        request: ProvisionRequest,
        boot: &BootReporter,
    ) -> CloudResult<MachineView> {
        self.check_managed_request(&request)?;
        let gate = self.claim_gate(&request.agent);
        let _guard = gate.lock().await;
        if self.has(&request.agent) {
            return Err(CloudError::BadState {
                machine: request.name,
                state: "agent already has a machine".into(),
                op: "bootstrap",
            });
        }
        // No fabricated machine_limit: this action itself reserves capacity.
        boot.skip(
            BootStage::Quota,
            "Aura API reserves the account slot at bootstrap",
        );
        let (result, mut unkept) = boot
            .run(BootStage::Create, self.bootstrap_slot(&request, boot))
            .await?;
        machine_facts(boot, &result.machine, &[]);
        boot.skip(BootStage::Configure, "the fleet API configured the node");
        let verified = boot
            .run(
                BootStage::Readiness,
                boot.wait(
                    BootStage::Readiness,
                    "verifying the node and confirming its launch",
                    None,
                    self.verify_launch(&result, request.model.as_deref(), &mut unkept),
                ),
            )
            .await;
        if let Err(error) = verified {
            self.note_plan_limit(&request.agent, &error);
            return Err(error);
        }
        tracing::info!(
            operation = "publish",
            "verified disposable work and cleanup; publishing managed claim"
        );
        // No await between publishing the claim and returning it to the
        // caller. Cancelling while waiting for ready still drops Unkept.
        unkept.disarm();
        Ok(self.publish_managed(&request, result))
    }

    async fn verify_launch(
        &self,
        slot: &BootstrappedAgent,
        model: Option<&str>,
        unkept: &mut Unkept,
    ) -> CloudResult<()> {
        self.verify_slot(slot, model).await?;
        if let Some(api) = self.provider.managed_bootstrap() {
            if let Err(error) = api.ready(&slot.machine).await {
                // A lost acknowledgement can mean the API already marked the
                // VM ready. Keep it for reconciliation without publishing it.
                unkept.disarm();
                return Err(error);
            }
        }
        Ok(())
    }

    /// When `error` is `agent`'s new machine refused for a usage limit,
    /// tell the server's client, which chose its plan account.
    fn note_plan_limit(&self, agent: &str, error: &CloudError) {
        if !super::managed_probe::met_plan_limit(error) {
            return;
        }
        if let Some(api) = self.provider.managed_bootstrap() {
            api.model_limited(agent);
        }
    }

    async fn verify_slot(&self, slot: &BootstrappedAgent, model: Option<&str>) -> CloudResult<()> {
        let machine = &slot.machine;
        let url = machine.url();
        let base = url.as_str();
        #[cfg(test)]
        let base = self.managed_probe_base.as_deref().unwrap_or(base);
        let plan = model
            .map(crate::managed::model::plan_for)
            .transpose()?
            .flatten();
        if machine.labels.get("aura.plan").map(String::as_str) != plan.map(|p| p.id()) {
            return Err(CloudError::Auth(
                "Managed VM did not confirm the selected plan.".into(),
            ));
        }
        let gateway = if model.is_some() && plan.is_none() {
            let api = self.provider.managed_bootstrap().ok_or_else(|| {
                CloudError::Auth("Managed Gateway authorization unavailable.".into())
            })?;
            Some(api.gateway_token(machine).await?)
        } else {
            None
        };
        super::managed_probe::verify(machine, base, &slot.node_token, model, gateway.as_ref()).await
    }

    async fn bootstrap_slot(
        &self,
        request: &ProvisionRequest,
        boot: &BootReporter,
    ) -> CloudResult<(BootstrappedAgent, Unkept)> {
        let boot = boot.clone();
        let provider = Arc::clone(&self.provider);
        let (name, agent, owner) = (
            request.name.clone(),
            request.agent.clone(),
            request.owner.clone(),
        );
        let install = self.settings.install.clone();
        let model = request.model.clone();
        // Even if the waiter goes away during the POST, receive its answer
        // before deciding whether there is a validated slot to destroy.
        tokio::spawn(
            async move {
                let managed = provider
                    .managed_bootstrap()
                    .ok_or(CloudError::InvalidResponse {
                        op: "bootstrap",
                        message: "managed startup unavailable".into(),
                    })?;
                let result = managed
                    .bootstrap_with_reporter(
                        &name,
                        &agent,
                        &owner,
                        &install,
                        model.as_deref(),
                        &boot,
                    )
                    .await?;
                let unkept = Unkept::bootstrapped(provider, result.machine.clone());
                Ok((result, unkept))
            }
            .in_current_span(),
        )
        .await
        .map_err(|err| CloudError::io("bootstrap a managed agent", std::io::Error::other(err)))?
    }

    fn publish_managed(
        &self,
        request: &ProvisionRequest,
        result: BootstrappedAgent,
    ) -> MachineView {
        let ledger = names::machine_ledger(&request.agent_zns);
        let mut entry = Self::claiming_entry(request, &result.machine, &ledger);
        entry.plans_sent = true;
        entry.node_token = Some(result.node_token);
        entry.claimed_at = Some(Instant::now());
        entry.node_protocol = result.claimed.protocol;
        entry.node_tools = result.claimed.tools;
        entry.node_features = result.claimed.features;
        entry.node_build = result.claimed.build;
        entry.state = VmState::Ready;
        self.created_row(&request.origin, &result.machine, &ledger);
        self.row(&ledger, &Self::base_row(VmEvent::Claimed, &result.machine));
        let view = self.entry_view(&request.agent, &entry);
        self.machines.lock().insert(request.agent.clone(), entry);
        view
    }

    /// [`Self::claim`] on a managed slot: the Aura API, which claimed the
    /// node at launch, claims it again with a token this hub draws. The
    /// API sends the owner and plan routes it recorded for the launch, so
    /// none are sent from here; a managed slot seals no agents.
    pub(super) async fn claim_managed(
        &self,
        api: &dyn ManagedBootstrap,
        agent: &str,
        target: &super::claim::ClaimTarget,
        seal: &[String],
    ) -> CloudResult<NodeClaimed> {
        if !seal.is_empty() {
            return Err(CloudError::BadState {
                machine: target.machine.name.clone(),
                state: "a managed slot holds one agent and seals none".into(),
                op: "claim",
            });
        }
        let (node_token, claimed) = api.reclaim(&target.machine, agent).await?;
        self.mark_claimed(agent, node_token, &claimed);
        if let Some(entry) = self.machines.lock().get_mut(agent) {
            entry.plans_sent = true;
        }
        self.row(
            &target.ledger,
            &Self::base_row(VmEvent::Claimed, &target.machine),
        );
        Ok(claimed)
    }
}
