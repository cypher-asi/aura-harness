//! The project snapshot a new machine starts from, and its commit,
//! which the machine's delta is taken against: fetched from `origin` when
//! this checkout lost it, and only rebuilt when `origin` lost it too.

use crate::snapshots::SnapshotRecord;
use crate::{delta, BootReporter, BootStage, CloudResult};

use super::{CloudHub, PlaceRequest};

impl CloudHub {
    /// The project snapshot a new machine starts from, rebuilt on the
    /// base when this repository doesn't have the snapshot's commit (the
    /// delta is taken against it) and can't fetch it from `origin`.
    pub(super) async fn project_snapshot(
        &self,
        request: &PlaceRequest,
        boot: &BootReporter,
    ) -> CloudResult<SnapshotRecord> {
        let record = self
            .snapshots
            .ensure_project_reported(
                &request.project_id,
                &request.project_dir,
                request.build_command.as_deref(),
                false,
                boot,
            )
            .await?;
        let Some(commit) = record.commit.clone() else {
            return Ok(record);
        };
        let dir = request.project_dir.clone();
        let wanted = commit.clone();
        let found = boot
            .wait(
                BootStage::Snapshot,
                format!(
                    "checking this checkout has the snapshot's commit {}",
                    short(&commit)
                ),
                None,
                tokio::task::spawn_blocking(move || delta::fetch_commit(&dir, &wanted)),
            )
            .await;
        // A check that couldn't run says nothing of the commit: keep the
        // snapshot rather than rebuild it for nothing.
        if found.unwrap_or(true) {
            return Ok(record);
        }
        let reason = format!(
            "the snapshot's commit {} is not in this checkout and origin doesn't have it",
            short(&commit)
        );
        tracing::info!(project = %request.project_id, %reason, "rebuilding the project snapshot");
        self.snapshots
            .rebuild_project_reported(
                &request.project_id,
                &request.project_dir,
                request.build_command.as_deref(),
                reason,
                boot,
            )
            .await
    }
}

/// The first 12 digits of `commit`.
fn short(commit: &str) -> &str {
    commit.get(..12).unwrap_or(commit)
}
