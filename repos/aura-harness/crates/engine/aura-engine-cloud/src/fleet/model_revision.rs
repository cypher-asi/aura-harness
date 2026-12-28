use super::{Entry, MachineView, VmFleet};
use crate::managed::model::{revision, REVISION};
use crate::provider::{MachineInfo, MachineStatus};
use crate::{CloudError, CloudResult};
use std::time::Duration;

fn transient_read(error: &CloudError) -> bool {
    match error {
        CloudError::Timeout { .. } | CloudError::Transport { .. } => true,
        CloudError::Rpc { code, .. } => {
            matches!(code.as_str(), "408" | "502" | "Unavailable" | "504")
        }
        _ => false,
    }
}

/// Only a fresh claim can advance the model fence of a waiting turn.
/// Keep both ends so an unrelated poll or selection cannot authorize it.
pub(super) struct WakeRevision {
    pub(super) before: u64,
    pub(super) after: u64,
}

impl WakeRevision {
    /// Called under the same allocation check and lock as claim publication.
    pub(super) fn apply(&self, entry: &mut Entry) -> bool {
        if revision(&entry.machine).ok() != Some(self.before) {
            return false;
        }
        entry
            .machine
            .labels
            .insert(REVISION.into(), self.after.to_string());
        true
    }
}

impl VmFleet {
    /// A launch receipt repeats the original labels. Read the live inventory
    /// only after the API has authenticated the waking node. An unavailable
    /// read leaves the old selection fence in force, never a second claim.
    pub(super) async fn wake_revision(
        &self,
        target: &MachineInfo,
    ) -> CloudResult<Option<WakeRevision>> {
        let read = self.provider.get(&target.name);
        let Ok(Ok(inventory)) = tokio::time::timeout(Duration::from_secs(5), read).await else {
            return Ok(None);
        };
        let Some(live) = inventory.filter(|live| {
            Self::same_claim_target(target, live)
                && matches!(
                    live.status,
                    MachineStatus::Running | MachineStatus::Creating
                )
        }) else {
            return Err(CloudError::UnconfirmedBootstrap(
                "the managed machine changed while confirming its model revision".into(),
            ));
        };
        if live.status != MachineStatus::Running {
            return Ok(None);
        }
        let before = revision(target)?;
        let after = revision(&live)?;
        Ok((after > before).then_some(WakeRevision { before, after }))
    }

    /// Commit only against the allocation and revision that authorized the
    /// request. Even a no-change reply must pass this fence before use.
    pub(crate) fn record_model_revision(&self, before: &MachineView, next: u64) -> bool {
        let mut machines = self.machines.lock();
        let Some(entry) = machines.get_mut(&before.agent) else {
            return false;
        };
        if entry.owner != before.owner
            || !entry.state.is_awake()
            || entry.node_token.is_none()
            || entry.machine.status != MachineStatus::Running
            || !Self::same_claim_target(&entry.machine, &before.machine)
            || !matches!((revision(&entry.machine), revision(&before.machine)),
                (Ok(current), Ok(expected)) if current == expected && next >= current)
        {
            return false;
        }
        entry
            .machine
            .labels
            .insert(REVISION.into(), next.to_string());
        true
    }

    /// A failed selection may have committed remotely. Refresh only its
    /// revision; never retry the turn or adopt a replacement machine here.
    pub(crate) async fn refresh_model_revision(&self, before: &MachineView) -> Option<MachineInfo> {
        // Recovery is best effort: keep the selection error and avoid waiting
        // another full fleet timeout if the connection stays down.
        let read = || self.provider.get(&before.machine.name);
        let result = match read().await {
            Err(err) if transient_read(&err) => {
                tokio::time::timeout(Duration::from_secs(5), read())
                    .await
                    .ok()?
            }
            other => other,
        };
        let info = result.ok()??;
        let old = revision(&before.machine).ok()?;
        let new = revision(&info).ok()?;
        (info.status == MachineStatus::Running
            && Self::same_claim_target(&info, &before.machine)
            && new > old
            && self.record_model_revision(before, new))
        .then_some(info)
    }
}
