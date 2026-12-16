//! Passing an owner's plan tokens on to their machines: the boxd
//! secrets, and the nodes that send calls with them.
//!
//! A refresh revokes the token it replaces. Setting the secret again is
//! not enough for a machine that runs: its node keeps connections to the
//! provider open through boxd's egress proxy, and a member mid-turn would
//! go on being refused. So whenever one of an owner's secrets holds
//! another value, each of their awake machines is sent its routes again
//! ([`VmFleet::resend_plans_if_awake`]), at work or idle: a new exec
//! session reads the placeholders again, and the node's next model call
//! opens a new connection.
//!
//! ## Invariants
//!
//! - A sync that changed no secret sends nothing to any machine.
//! - Never more than [`RESYNC_AT_ONCE`] claims at once, and never behind
//!   a wake or an update: a machine asleep or being claimed gets its
//!   routes before its next work.
//! - A machine that could not be sent its routes keeps them owed.
//!
//! [`VmFleet::resend_plans_if_awake`]: crate::fleet::VmFleet::resend_plans_if_awake

use aura_core_auth::Owner;
use futures_util::StreamExt as _;

use super::CloudHub;
use crate::plans::PlanSync;
use crate::CloudResult;

/// Most nodes sent their routes at once.
pub const RESYNC_AT_ONCE: usize = 4;

/// What renewing an owner's machines' plan routes did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlanResync {
    /// The owner's machines, each renewed
    pub machines: usize,
    /// Those awake, whose nodes were sent their routes at once
    pub sent_now: usize,
}

impl CloudHub {
    /// Push `owner`'s current plan tokens to boxd now (a token was
    /// renewed, or they linked or re-linked a plan), and, when a secret
    /// changed, send their awake machines' nodes their routes again.
    pub async fn sync_plans(&self, owner: &Owner) {
        let Some(sync) = self.plan_sync() else {
            return;
        };
        if !sync.tick(std::slice::from_ref(owner)).await.is_empty() {
            self.renew_routes(owner, &sync).await;
        }
    }

    /// [`Self::sync_plans`] for every owner with placed agents: the
    /// hub's timer, which finds the tokens another aura process over the
    /// same vault refreshed.
    pub(super) async fn sync_all_plans(&self) {
        let Some(sync) = self.plan_sync() else {
            return;
        };
        for owner in sync.tick(&self.owners()).await {
            self.renew_routes(&owner, &sync).await;
        }
    }

    /// Make sure every machine of `owner` uses their plan tokens as they
    /// stand: every secret set again ([`PlanSync::force_sync`]), each
    /// machine's secrets read again and its node's routes renewed, sent
    /// at once to awake nodes, at work or idle, [`RESYNC_AT_ONCE`] at a
    /// time so boxd never gets a burst; the others get them before their
    /// next work.
    ///
    /// # Errors
    ///
    /// When boxd refuses a secret.
    pub async fn resync_plans(&self, owner: &Owner) -> CloudResult<PlanResync> {
        let Some(sync) = self.plan_sync() else {
            return Ok(PlanResync::default());
        };
        sync.force_sync(owner).await?;
        Ok(self.renew_routes(owner, &sync).await)
    }

    /// Send every awake machine of `owner` its plan routes as they stand
    /// now, its secrets read again first.
    async fn renew_routes(&self, owner: &Owner, sync: &PlanSync) -> PlanResync {
        let plans = sync.templates(owner);
        let agents: Vec<String> = (self.placed().into_iter())
            .filter(|(_, placed)| placed.owner() == *owner)
            .map(|(hex, _)| hex)
            .collect();
        for agent in &agents {
            self.fleet.set_plans(agent, plans.clone());
            self.fleet.refresh_plans(agent);
        }
        let sent: Vec<bool> = futures_util::stream::iter(agents.clone())
            .map(|agent: String| async move {
                match self.fleet.resend_plans_if_awake(&agent).await {
                    Ok(sent) => sent,
                    Err(err) => {
                        tracing::warn!(%agent, error = %err, "could not send a node its renewed plan routes; it gets them before its next work");
                        false
                    }
                }
            })
            .buffer_unordered(RESYNC_AT_ONCE)
            .collect()
            .await;
        let done = PlanResync {
            machines: agents.len(),
            sent_now: sent.into_iter().filter(|sent| *sent).count(),
        };
        tracing::info!(
            machines = done.machines,
            sent_now = done.sent_now,
            "plan routes renewed on the owner's machines"
        );
        done
    }
}
