//! The sync phase (`docs/cloud-boot/phases.md`, 11): the agent's committed
//! history goes to `/workspace` on its launched node as a bundle over the
//! node's authenticated HTTP (`sync/upload.rs`), then its record is
//! imported.
//!
//! # Invariants
//!
//! - The node receives a bundle, never a GitHub clone, and an enrolled
//!   slot (`aura.recovery`) is seeded only from the verified recovery
//!   project. The API separately checks the completed seed; this hub is
//!   not grant authority.
//! - Idempotent: the upload is keyed by the bundle's digest and the node
//!   owns the offset; the import appends from the node's head.
//!
//! # Failure modes
//!
//! A failed upload or import is `WORKSPACE_SYNC_FAILED` naming the step,
//! with the node's fixed failure text masked ([`MaskedTail`]). The caller
//! cancels the launch.

mod upload;

use aura_launch::wire::messages::{self, SyncStep};
use aura_launch::wire::MaskedTail;

use crate::delta::{self, HistoryBundle};
use crate::fleet::MachineView;
use crate::github::RepoRef;
use crate::hub::{CloudHub, PlaceRequest};
use crate::{BootReporter, BootStage, CloudError, CloudResult};

pub(crate) use upload::upload;

/// The recovery project, the only one an enrolled slot may be seeded from.
const RECOVERY_REPO_ID: u64 = 1_127_937_869;
const RECOVERY_REPO: &str = "cypher-asi/aura-harness";

impl CloudHub {
    /// Seed `view`'s workspace with `bundle` on `branch`, then import the
    /// agent's record, as the `SyncFiles` and `ImportRecord` stages.
    ///
    /// # Errors
    /// `WORKSPACE_SYNC_FAILED` ([`CloudError::Launch`]) for a failed upload
    /// or import; [`CloudError::Auth`] when an enrolled slot's project is
    /// not the verified recovery project.
    pub(crate) async fn sync_launched(
        &self,
        request: &PlaceRequest,
        view: &MachineView,
        bundle: HistoryBundle,
        branch: &str,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        boot.run(BootStage::SyncFiles, async {
            if view.machine.labels.contains_key("aura.recovery") {
                self.check_recovery_project(request).await?;
            }
            let node = self.node(&view.agent)?;
            upload(&node, bundle, branch)
                .await
                .map_err(|error| sync_failed(SyncStep::Upload, &error))
        })
        .await?;
        boot.run(BootStage::ImportRecord, async {
            self.import_record(request, view, boot)
                .await
                .map_err(|error| sync_failed(SyncStep::Import, &error))
        })
        .await
    }

    async fn check_recovery_project(&self, request: &PlaceRequest) -> CloudResult<()> {
        let dir = request.project_dir.clone();
        let repo = tokio::task::spawn_blocking(move || delta::origin_url(&dir))
            .await
            .ok()
            .flatten()
            .as_deref()
            .and_then(RepoRef::from_remote)
            .ok_or_else(|| CloudError::Auth("Recovery requires a verified project".into()))?;
        let bound = self.repo_sync().binding(&repo).await?;
        if !bound
            .is_some_and(|b| b.id == RECOVERY_REPO_ID && b.canonical.full_name() == RECOVERY_REPO)
        {
            return Err(CloudError::Auth(
                "Recovery project selection mismatch".into(),
            ));
        }
        Ok(())
    }
}

/// `error` from `step` as the launch's sync failure. Only a node's own
/// failure text is quoted, masked; the hub's errors are named, not quoted.
pub(super) fn sync_failed(step: SyncStep, error: &CloudError) -> CloudError {
    let said = match error {
        CloudError::Node { message, .. } => message.clone(),
        other => other.to_string(),
    };
    CloudError::Launch(Box::new(messages::workspace_sync_failed(
        step,
        &MaskedTail::from_output(&said),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_launch::wire::{Code, Next, Phase};

    #[test]
    fn a_failed_step_is_named_and_the_nodes_text_masked() {
        let secret = "a".repeat(64);
        for (step, named) in [
            (SyncStep::Upload, "uploading the history bundle"),
            (SyncStep::Import, "importing the agent's record"),
        ] {
            let error = CloudError::Node {
                node: "aura-vm-1".into(),
                op: "initialize managed workspace",
                message: format!("workspace upload returned HTTP 409; token {secret}"),
            };
            let CloudError::Launch(failure) = sync_failed(step, &error) else {
                panic!("not a launch failure");
            };
            assert_eq!(failure.code, Code::WorkspaceSyncFailed);
            assert_eq!(failure.phase, Phase::Sync);
            assert_eq!(failure.next, Next::Retry);
            assert!(failure.message.contains(named), "{}", failure.message);
            assert!(failure.message.contains("HTTP 409"), "{}", failure.message);
            assert!(!failure.message.contains(&secret), "{}", failure.message);
        }
    }
}
