//! Sending the hub's aura build to a machine: fetched from the merge
//! queue runner's build cache when the hub's build came from there
//! (`build_fetch.rs`), else packed and uploaded from this computer, a
//! few machines at a time.
//!
//! ## Invariants
//!
//! - The upload is the fallback for every way the fetch can miss: a
//!   boot never fails, nor gets another build, because of the cache.
//! - At most [`BUILD_UPLOADS_AT_ONCE`] builds are uploaded at once across
//!   the hub: every upload shares this computer's link and has its own
//!   limit, so a channel's members all uploading together all run out of
//!   time together.
//! - A build is packed once per digest, and unpacked on the machine at
//!   [`STAGED_BINARY`], where the install steps find it.

use std::sync::Arc;

use tokio::sync::SemaphorePermit;

use super::update::{STAGED_BINARY, UPDATE_STEP_TIMEOUT};
use super::VmFleet;
use crate::boot::{human_bytes, BootReporter, BootStage};
use crate::boxd::upload_timeout;
use crate::error::{CloudError, CloudResult};
use crate::snapshots;

/// Most builds uploaded to machines at once.
pub(super) const BUILD_UPLOADS_AT_ONCE: usize = 2;
/// Where a machine gets the packed build.
pub(super) const STAGED_PACKED: &str = "/tmp/aura.update.gz";
/// Unpacks the packed build at [`STAGED_BINARY`].
pub(super) const UNPACK_STAGED: &str =
    "set -e; gzip -dc /tmp/aura.update.gz > /tmp/aura.update; rm -f /tmp/aura.update.gz";

/// The build packed last: its digest and packed bytes.
pub(super) type PackedBuild = Option<(String, Arc<Vec<u8>>)>;

impl VmFleet {
    /// Put `binary`, the hub's build with digest `digest`, at
    /// [`STAGED_BINARY`] on `machine` under `stage`: fetched from the
    /// runner's build cache when it can be, else packed, uploaded once
    /// one of the [`BUILD_UPLOADS_AT_ONCE`] turns is free, showing the
    /// bytes sent, then unpacked there.
    pub(super) async fn stage_build(
        &self,
        machine: &str,
        (binary, digest): (&[u8], &str),
        stage: BootStage,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        if self
            .fetch_cached(machine, (binary, digest), stage, boot)
            .await
        {
            return Ok(());
        }
        let packed = self.packed_build(binary, digest).await?;
        boot.log(
            stage,
            false,
            format!(
                "upload aura {digest} ({}, packed from {})",
                human_bytes(packed.len() as u64),
                human_bytes(binary.len() as u64)
            ),
        );
        let turn = self.upload_turn(stage, boot).await?;
        self.upload_packed(machine, STAGED_PACKED, (&packed, digest), stage, boot)
            .await?;
        drop(turn);
        self.unpack_staged(machine, digest, stage, boot).await
    }

    /// Upload `packed`, the build with digest `digest`, to `path` on
    /// `machine`, showing the bytes sent under `stage`.
    pub(super) async fn upload_packed(
        &self,
        machine: &str,
        path: &str,
        (packed, digest): (&[u8], &str),
        stage: BootStage,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        let total = packed.len() as u64;
        let limit = upload_timeout(total);
        boot.progress(stage, 0, total);
        boot.wait(
            stage,
            format!(
                "uploading aura {digest} ({}) to {machine}",
                human_bytes(total)
            ),
            Some(limit),
            self.provider.upload_reported(
                machine,
                path,
                packed.to_vec(),
                &mut |sent, total| {
                    boot.progress(stage, sent, total);
                    boot.waiting(
                        stage,
                        snapshots::uploading(path, sent, total, machine),
                        Some(limit),
                    );
                },
            ),
        )
        .await?;
        Ok(())
    }

    /// Unpack the uploaded build with digest `digest` at [`STAGED_BINARY`]
    /// on `machine`, under `stage`.
    async fn unpack_staged(
        &self,
        machine: &str,
        digest: &str,
        stage: BootStage,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        let out = boot
            .wait(
                stage,
                format!("unpacking aura {digest} to {STAGED_BINARY} on {machine}"),
                Some(UPDATE_STEP_TIMEOUT),
                self.provider
                    .exec(machine, UNPACK_STAGED, None, UPDATE_STEP_TIMEOUT),
            )
            .await?;
        if out.success() {
            return Ok(());
        }
        Err(CloudError::ExecFailed {
            machine: machine.to_string(),
            command: "unpack the hub's aura build".into(),
            exit_code: out.exit_code,
            stderr: out.stderr_summary(400),
        })
    }

    /// `binary` (digest `digest`) packed, packing it unless it was the
    /// last build packed.
    pub(super) async fn packed_build(&self, binary: &[u8], digest: &str) -> CloudResult<Arc<Vec<u8>>> {
        let mut last = self.packed_build.lock().await;
        if let Some((_, packed)) = last.as_ref().filter(|(packed, _)| packed == digest) {
            return Ok(Arc::clone(packed));
        }
        let owned = binary.to_vec();
        let packed = tokio::task::spawn_blocking(move || crate::build_cache::store::pack(&owned))
            .await
            .map_err(|err| CloudError::io("pack the hub's aura build", std::io::Error::other(err)))?
            .map_err(|err| CloudError::io("pack the hub's aura build", err))?;
        let packed = Arc::new(packed);
        *last = Some((digest.to_string(), Arc::clone(&packed)));
        Ok(packed)
    }

    /// One of the [`BUILD_UPLOADS_AT_ONCE`] turns to upload a build,
    /// waited for under `stage` while none is free.
    pub(super) async fn upload_turn(
        &self,
        stage: BootStage,
        boot: &BootReporter,
    ) -> CloudResult<SemaphorePermit<'_>> {
        if let Ok(turn) = self.build_uploads.try_acquire() {
            return Ok(turn);
        }
        boot.wait(
            stage,
            format!(
                "waiting for the aura uploads to other machines ({BUILD_UPLOADS_AT_ONCE} at a time)"
            ),
            None,
            self.build_uploads.acquire(),
        )
        .await
        .map_err(|err| {
            CloudError::io(
                "wait to upload the hub's aura build",
                std::io::Error::other(err),
            )
        })
    }
}

#[cfg(test)]
pub(super) fn unpack(packed: &[u8]) -> Vec<u8> {
    use std::io::Read as _;
    let mut binary = Vec::new();
    flate2::read::GzDecoder::new(packed)
        .read_to_end(&mut binary)
        .unwrap_or_else(|err| panic!("not gzip: {err}"));
    binary
}
