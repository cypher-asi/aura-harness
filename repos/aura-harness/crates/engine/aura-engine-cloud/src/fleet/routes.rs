//! Each node's plan routes, kept current. The accounts an owner links
//! change while their machines live, and a machine made before one of
//! its owner's plan secrets existed doesn't list it. So a node gets its
//! routes as they stand before its next work ([`VmFleet::set_plans`]), on
//! the tokens it holds, and every secret they name is attached to its
//! machine first, so the node can fill each route's placeholder.

use aura_core_protocol::cloud::{PlanTemplate, VaultEnv};

use super::claim::ClaimTarget;
use super::{VmFleet, VmState};
use crate::error::CloudResult;
use crate::names;

impl VmFleet {
    /// Route the plan calls of `agent`'s node by `plans`: its next claim
    /// sends them, and a node claimed already gets them before its next
    /// work ([`Self::ensure_awake`]).
    pub fn set_plans(&self, agent: &str, plans: Vec<PlanTemplate>) {
        if let Some(entry) = self.machines.lock().get_mut(agent) {
            if entry.plans != plans {
                entry.plans = plans;
                entry.plans_sent = false;
            }
        }
    }

    /// Have `agent`'s node export `env`, its owner's vault entries it may
    /// use: sent with its plan routes before its next work.
    pub fn set_vault_env(&self, agent: &str, env: Vec<VaultEnv>) {
        if let Some(entry) = self.machines.lock().get_mut(agent) {
            if entry.vault_env != env {
                entry.vault_env = env;
                entry.plans_sent = false;
            }
        }
    }

    /// The plan routes `agent`'s node is to have.
    #[must_use]
    pub fn plans(&self, agent: &str) -> Option<Vec<PlanTemplate>> {
        let machines = self.machines.lock();
        machines.get(agent).map(|entry| entry.plans.clone())
    }

    /// Send `agent`'s node its plan routes again before its next work, the
    /// secrets its machine lists read again first: a retry after a plan
    /// limit then mends a route that an attach boxd refused left out.
    pub fn refresh_plans(&self, agent: &str) {
        if let Some(entry) = self.machines.lock().get_mut(agent) {
            entry.plans_sent = false;
            entry.attached.clear();
        }
    }

    /// Send `agent`'s node its plan routes now, its machine's secrets
    /// read again first, when the machine is awake and claimed, at work
    /// or idle, and its node lacks them. Returns whether they were sent;
    /// a machine asleep or being claimed gets them before its next work,
    /// as ever: this never waits behind a wake or an update.
    ///
    /// A turn running there goes on undisturbed: the claim carries the
    /// tokens the node holds, and the node only swaps its routes, so the
    /// turn's next model call uses them. That is how a renewed plan
    /// token reaches a member mid-turn.
    ///
    /// # Errors
    ///
    /// When the claim command fails.
    pub async fn resend_plans_if_awake(&self, agent: &str) -> CloudResult<bool> {
        let gate = self.claim_gate(agent);
        let Ok(_one) = gate.try_lock() else {
            return Ok(false);
        };
        let ready = self.machines.lock().get(agent).is_some_and(|entry| {
            matches!(entry.state, VmState::Ready | VmState::Busy)
                && entry.node_token.is_some()
                && !entry.plans_sent
        });
        if !ready {
            return Ok(false);
        }
        self.resend_plans(agent).await?;
        Ok(true)
    }

    /// Have `target`'s machine list each of its owner's plan secrets that
    /// its routes name. A failure is only logged: the node then routes by
    /// the accounts it reaches.
    pub(super) async fn attach_plan_secrets(&self, agent: &str, target: &ClaimTarget) {
        let vault = (target.vault_env.iter()).map(|env| env.secret.clone());
        let names: Vec<String> = (target.plans.iter())
            .map(|plan| plan.env.clone())
            .filter(|env| names::is_plan_secret_of(env, &target.owner))
            .chain(vault.filter(|secret| names::is_vault_secret_of(secret, &target.owner)))
            .collect();
        let listed = self
            .machines
            .lock()
            .get(agent)
            .is_some_and(|entry| (names.iter()).all(|name| entry.attached.contains(name)));
        if names.is_empty() || listed {
            return;
        }
        let machine = &target.machine.name;
        match self.provider.attach_secrets(machine, &names).await {
            Ok(attached) => {
                if let Some(entry) = self.machines.lock().get_mut(agent) {
                    entry.attached = attached;
                }
            }
            Err(err) => {
                tracing::warn!(%agent, %machine, error = %err, "could not give the machine its owner's plan secrets; its node routes by the accounts it reaches");
            }
        }
    }

    /// Send `agent`'s node the plan routes it is to have, on the tokens it
    /// holds, so work running there goes on undisturbed. Its caller holds
    /// the agent's claim gate.
    ///
    /// # Errors
    ///
    /// When the agent has no machine, or the claim command fails.
    pub(super) async fn resend_plans(&self, agent: &str) -> CloudResult<()> {
        let target = self.claim_target(agent)?;
        let Some(node_token) = self.node_token(agent) else {
            return Ok(());
        };
        self.attach_plan_secrets(agent, &target).await;
        let claim = self.node_claim(&target, &node_token, &[]);
        self.send_claim(&target.machine, &claim).await?;
        self.note_plans_sent(agent, &claim.plans);
        tracing::info!(%agent, machine = %target.machine.name, routes = claim.plans.len(), "the node has its owner's plan routes as they stand");
        Ok(())
    }

    /// `agent`'s node took `sent`: its routes are current, unless they
    /// changed meanwhile.
    pub(super) fn note_plans_sent(&self, agent: &str, sent: &[PlanTemplate]) {
        if let Some(entry) = self.machines.lock().get_mut(agent) {
            if entry.plans == sent {
                entry.plans_sent = true;
            }
        }
    }
}
