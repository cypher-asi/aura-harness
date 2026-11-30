//! Saving a builder as its snapshot, and waiting until boxd has it ready.

use std::time::Duration;

use super::{SnapshotBuilder, READY_WAIT};
use crate::boot::{BootReporter, BootStage};
use crate::boxd::CREATE_TIMEOUT;
use crate::error::{CloudError, CloudResult};

impl SnapshotBuilder {
    /// Save `builder` as `snapshot` and wait until boxd has it ready.
    /// Returns its version.
    pub(super) async fn save(
        &self,
        builder: &str,
        snapshot: &str,
        boot: &BootReporter,
    ) -> CloudResult<u64> {
        boot.log(
            BootStage::Snapshot,
            false,
            format!("saving snapshot {snapshot}"),
        );
        let saved = boot
            .wait(
                BootStage::Snapshot,
                format!("boxd is saving {builder} as snapshot {snapshot}"),
                Some(CREATE_TIMEOUT),
                self.provider.save_snapshot(builder, snapshot),
            )
            .await?;
        let deadline = tokio::time::Instant::now() + READY_WAIT;
        let ready = format!(
            "boxd is getting snapshot {snapshot} v{} ready",
            saved.version
        );
        // One wait for the whole poll, its line updated with what boxd
        // last said; an update that doesn't clear it keeps its clock.
        let poll = self.poll_ready(snapshot, saved.version, deadline, &ready, boot);
        boot.wait(BootStage::Snapshot, ready.clone(), Some(READY_WAIT), poll)
            .await
    }

    /// Ask boxd about `snapshot` until it is ready at `version` or later,
    /// or `deadline` passes, adding what boxd says to the `ready` line.
    async fn poll_ready(
        &self,
        snapshot: &str,
        version: u64,
        deadline: tokio::time::Instant,
        ready: &str,
        boot: &BootReporter,
    ) -> CloudResult<u64> {
        loop {
            let found = self.provider.snapshot(snapshot).await?;
            if found
                .as_ref()
                .is_some_and(|s| s.is_ready() && s.version >= version)
            {
                return Ok(version);
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(CloudError::Timeout {
                    op: "CreateSnapshot",
                    after: READY_WAIT,
                });
            }
            let status = found.map_or_else(
                || "not listed yet".to_string(),
                |s| format!("{} at v{}", s.status, s.version),
            );
            boot.waiting(
                BootStage::Snapshot,
                format!("{ready} (boxd says {status})"),
                Some(READY_WAIT),
            );
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
}
