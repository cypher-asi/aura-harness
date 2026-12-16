//! Keeping a member's machine for its recovery window instead of
//! destroying it (`docs/unshipped-work.md`, R5.1).
//!
//! ## Invariants
//!
//! - A kept machine is no agent's any more: renamed to
//!   [`names::kept_name`] (its agent's next machine may take its name)
//!   and labeled [`ROLE_KEPT`], so neither the orphan sweep nor
//!   [`VmFleet::machine_listed_for`] takes it.
//! - boxd deletes it at the end of the window ([`VmProvider::set_delete_after`]),
//!   whether or not this app runs then.
//! - A keep that can't be set up in full destroys the machine, as before
//!   keeping existed: nothing is left that nobody deletes.

use std::collections::BTreeMap;
use std::time::Duration;

use aura_core_types::time::now_ms;
use aura_core_types::{VmEvent, VmPayload};

use super::{VmFleet, VmState};
use crate::error::CloudResult;
use crate::names::{
    self, LABEL_AGENT, LABEL_INSTALL, LABEL_KEPT_FROM, LABEL_KEPT_UNTIL, LABEL_ROLE, ROLE_KEPT,
};
use crate::provider::VmProvider;

/// What happens to a machine its agent leaves without a copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachineEnd {
    /// It is destroyed
    Destroy,
    /// It is kept, hibernated, this long, then boxd deletes it
    Keep(Duration),
}

/// A machine kept for recovery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptMachine {
    /// Its name now
    pub name: String,
    /// The agent it was the machine of, hex
    pub agent: String,
    /// Its name while in use
    pub was: String,
    /// When boxd deletes it, Unix milliseconds
    pub until_ms: u64,
}

/// How a machine's end went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    /// Destroyed; its id when there was a machine, for
    /// [`VmFleet::settle_usage`]
    Destroyed(Option<String>),
    /// Kept for recovery
    Kept(KeptMachine),
}

impl VmFleet {
    /// End `agent`'s machine for `reason` as `end` says.
    ///
    /// # Errors
    ///
    /// When boxd refuses the destroy (the machine is kept and listed).
    pub async fn end(&self, agent: &str, reason: &str, end: MachineEnd) -> CloudResult<Ended> {
        match end {
            MachineEnd::Destroy => self.destroy(agent, reason).await.map(Ended::Destroyed),
            MachineEnd::Keep(keep_for) => self.keep(agent, reason, keep_for).await,
        }
    }

    /// Keep `agent`'s machine for `keep_for`: renamed, labeled, set to be
    /// deleted then and hibernated, and no longer the agent's. Destroyed
    /// instead when it can't be set aside.
    async fn keep(&self, agent: &str, reason: &str, keep_for: Duration) -> CloudResult<Ended> {
        let Some((machine, asleep)) = self.machines.lock().get(agent).map(|entry| {
            let asleep = matches!(entry.state, VmState::Hibernated);
            (entry.machine.name.clone(), asleep)
        }) else {
            return Ok(Ended::Destroyed(None));
        };
        let now = now_ms();
        let kept = KeptMachine {
            name: names::kept_name(&machine, now),
            agent: agent.to_string(),
            was: machine.clone(),
            until_ms: now.saturating_add(u64::try_from(keep_for.as_millis()).unwrap_or(u64::MAX)),
        };
        if let Err(err) = self.provider.rename(&machine, &kept.name).await {
            tracing::warn!(%agent, %machine, error = %err, "could not keep the machine for recovery; destroying it");
            return self.destroy(agent, reason).await.map(Ended::Destroyed);
        }
        if let Some(entry) = self.machines.lock().get_mut(agent) {
            entry.machine.name.clone_from(&kept.name);
        }
        let install = &self.settings.install;
        let aside = set_aside(self.provider.as_ref(), (&kept, install), keep_for, asleep);
        if let Err(err) = aside.await {
            tracing::warn!(%agent, machine = %kept.name, error = %err, "could not keep the machine for recovery; destroying it");
            return self.destroy(agent, reason).await.map(Ended::Destroyed);
        }
        self.forget_kept(agent, reason, &kept);
        Ok(Ended::Kept(kept))
    }

    /// Drop kept `agent`'s machine from the fleet and write its row.
    fn forget_kept(&self, agent: &str, reason: &str, kept: &KeptMachine) {
        let Some(entry) = self.machines.lock().remove(agent) else {
            return;
        };
        let until = chrono::DateTime::from_timestamp_millis(
            i64::try_from(kept.until_ms).unwrap_or(i64::MAX),
        )
        .map_or_else(|| kept.until_ms.to_string(), |at| at.to_rfc3339());
        tracing::info!(
            member = %agent, machine = %kept.name, was = %kept.was, until = %until, %reason,
            "Kept a member's machine for recovery"
        );
        self.row(
            &entry.ledger,
            &VmPayload {
                reason: Some(format!("{reason}; kept for recovery until {until}")),
                ..Self::base_row(VmEvent::Hibernated, &entry.machine)
            },
        );
    }

    /// The machines kept for recovery of the agent `agent` (hex), from
    /// boxd's list.
    ///
    /// # Errors
    ///
    /// When the machines can't be listed.
    pub async fn kept_machines(&self, agent: &str) -> CloudResult<Vec<KeptMachine>> {
        let selector = [
            names::install_selector(&self.settings.install),
            format!("{LABEL_ROLE}={ROLE_KEPT}"),
            format!("{LABEL_AGENT}={agent}"),
        ];
        let machines = self.provider.list(&selector).await?;
        let mut kept: Vec<KeptMachine> = machines
            .into_iter()
            .map(|machine| KeptMachine {
                agent: agent.to_string(),
                was: machine
                    .labels
                    .get(LABEL_KEPT_FROM)
                    .cloned()
                    .unwrap_or_default(),
                until_ms: (machine.labels.get(LABEL_KEPT_UNTIL))
                    .and_then(|secs| secs.parse::<u64>().ok())
                    .map_or(0, |secs| secs.saturating_mul(1000)),
                name: machine.name,
            })
            .collect();
        kept.sort_by_key(|kept| std::cmp::Reverse(kept.until_ms));
        Ok(kept)
    }
}

/// Label renamed machine `kept` of `install`, have boxd delete it after
/// `keep_for`, and hibernate it unless it is `asleep` already (a failed
/// hibernate only costs; it is logged).
async fn set_aside(
    provider: &dyn VmProvider,
    (kept, install): (&KeptMachine, &str),
    keep_for: Duration,
    asleep: bool,
) -> CloudResult<()> {
    let labels = BTreeMap::from([
        (LABEL_INSTALL.to_string(), install.to_string()),
        (LABEL_AGENT.to_string(), kept.agent.clone()),
        (LABEL_ROLE.to_string(), ROLE_KEPT.to_string()),
        (
            LABEL_KEPT_UNTIL.to_string(),
            (kept.until_ms / 1000).to_string(),
        ),
        (LABEL_KEPT_FROM.to_string(), kept.was.clone()),
    ]);
    provider.set_labels(&kept.name, &labels).await?;
    provider
        .set_delete_after(&kept.name, keep_for.as_secs().max(1))
        .await?;
    if !asleep {
        if let Err(err) = provider.hibernate(&kept.name).await {
            tracing::warn!(machine = %kept.name, error = %err, "a kept machine couldn't be hibernated; it runs until boxd deletes it");
        }
    }
    Ok(())
}
