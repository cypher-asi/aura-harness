//! Complete model authorization before submitting a turn. A stale revision
//! is rejected before the API changes anything. No other refusal or uncertain
//! write grants permission to repeat a selection.
use super::*;
use crate::fleet::VmFleet;
use crate::managed::ManagedProvider;
use crate::provider::MachineInfo;
use aura_core_auth::Owner;
use serde_json::Value;

// Changing accounts or billing routes requires an explicit selection.
// Claude has no per-account binding in the current wire format.
fn matches_route(machine: &MachineInfo, plan: Option<&Value>) -> bool {
    let labels = &machine.labels;
    let Some(plan) = plan else {
        return ["aura.plan", "aura.plan_binding", "aura.model_nonce"]
            .iter()
            .all(|key| !labels.contains_key(*key));
    };
    let (Some(generation), Some(account)) =
        (labels.get("aura.generation"), plan["account_id"].as_str())
    else {
        return false;
    };
    let binding = blake3::hash(format!("{generation}:{account}").as_bytes()).to_hex();
    plan["provider"] == "chatgpt"
        && !account.is_empty()
        && labels.get("aura.plan").is_some_and(|p| p == "chatgpt")
        && labels
            .get("aura.plan_binding")
            .is_some_and(|b| b == binding.as_str())
        && labels
            .get("aura.model_nonce")
            .is_some_and(|s| crate::build_cache::is_sha256(s))
}

impl CloudHub {
    /// Polling can clear a claim while an authorization is in flight.
    /// A power state alone cannot bind a grant to this node.
    fn has_model_claim(&self, awake: &MachineView) -> bool {
        self.fleet
            .claimed_machine(&awake.agent)
            .is_some_and(|(machine, _)| VmFleet::same_claim_target(&machine, &awake.machine))
    }

    pub(super) async fn authorize_awake(
        &self,
        provider: &ManagedProvider,
        owner: &Owner,
        mut awake: MachineView,
        plan: Option<&Value>,
    ) -> CloudResult<(Option<BoxdToken>, u64)> {
        let mut refreshed = false;
        loop {
            if !awake.state.is_awake()
                || !self.has_model_claim(&awake)
                || &provider.model_owner(&awake)? != owner
            {
                return Err(stale());
            }
            let expected = revision(&awake.machine)?;
            match provider.select_model(&awake.machine, expected, plan).await {
                Ok((next, token)) => {
                    if !self.has_model_claim(&awake)
                        || &provider.model_owner(&awake)? != owner
                        || !self.fleet.record_model_revision(&awake, next)
                    {
                        return Err(stale());
                    }
                    return Ok((token, next));
                }
                Err(err) => {
                    let live = self.fleet.refresh_model_revision(&awake).await;
                    let Some(info) = live.filter(|info| {
                        !refreshed
                            && matches!(err, CloudError::StaleModelRevision(_))
                            && matches_route(info, plan)
                    }) else {
                        return Err(selection_failed(&err));
                    };
                    let current = self.bound_machine(&awake.agent)?;
                    if !VmFleet::same_claim_target(&current.machine, &info)
                        || revision(&current.machine)? != revision(&info)?
                    {
                        return Err(stale());
                    }
                    refreshed = true;
                    awake = current;
                }
            }
        }
    }
}
