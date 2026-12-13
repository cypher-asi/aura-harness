//! Remembering the cloud build the last base build refused, by its
//! digest: a refusal ([`CloudError::is_cloud_binary`]) is the same for
//! every start until the file changes, so the starts after it are
//! refused at once instead of each making a builder that fails the same
//! way, and the hub rebuilds the file meanwhile when it can.

use super::binary::LocalBinary;
use super::cloud_build::{log_path, SCRIPT};
use super::{SnapshotBuilder, SnapshotRecord};
use crate::boot::BootReporter;
use crate::error::{CloudError, CloudResult};

/// A cloud build a base build refused, and why.
#[derive(Debug)]
pub(super) struct RefusedBinary {
    /// The file's digest ([`super::binary_digest`])
    digest: String,
    error: CloudError,
}

impl SnapshotBuilder {
    /// Refuse `local` again when the last base build refused the same
    /// file, with the error it refused it for.
    pub(super) fn refuse_binary_again(
        &self,
        local: &LocalBinary,
        boot: &BootReporter,
    ) -> CloudResult<()> {
        let again = self
            .refused
            .lock()
            .as_ref()
            .filter(|refused| refused.digest == local.digest)
            .and_then(|refused| refused.error.cloud_binary_copy());
        let Some(error) = again else {
            return Ok(());
        };
        boot.fact(
            "cloud binary",
            format!(
                "{}: refused by the last base build; not tried again until it changes",
                local.path.display()
            ),
        );
        Err(error)
    }

    /// Remember how a base build of the cloud build `digest` (`None` when
    /// the hub uploads none) ended: a refusal of the file is kept, and a
    /// rebuild of it started; a build that worked forgets it.
    pub(super) fn remember_binary(
        &self,
        digest: Option<&str>,
        outcome: &CloudResult<SnapshotRecord>,
        boot: &BootReporter,
    ) {
        let error = match outcome {
            Ok(_) => {
                self.refused.lock().take();
                return;
            }
            Err(err) => err.cloud_binary_copy(),
        };
        let (Some(digest), Some(error)) = (digest, error) else {
            return;
        };
        *self.refused.lock() = Some(RefusedBinary {
            digest: digest.to_string(),
            error,
        });
        self.rebuild_refused(boot);
    }

    /// Rebuild the refused cloud build, saying so on `boot` while a
    /// rebuild runs.
    fn rebuild_refused(&self, boot: &BootReporter) {
        let Some(path) = self.binary_path() else {
            return;
        };
        let started = self.cloud_build.rebuild(&path);
        if started || self.cloud_build.running() {
            let source = if self.cloud_build.building_locally() {
                format!("with {SCRIPT} (log: {})", log_path(&path).display())
            } else {
                "from the runner cache".to_string()
            };
            boot.fact(
                "cloud binary",
                format!(
                    "rebuilding it {source}; starts waiting for it try again \
                     once it is installed"
                ),
            );
        }
    }

    /// The digest of the cloud build the last base build refused, while
    /// that refusal stands.
    pub(crate) fn refused_binary(&self) -> Option<String> {
        self.refused
            .lock()
            .as_ref()
            .map(|refused| refused.digest.clone())
    }

    /// Where the rebuild of the cloud build under way writes its output,
    /// while one runs.
    pub(crate) fn binary_rebuild_log(&self) -> Option<std::path::PathBuf> {
        let path = self.binary_path()?;
        self.cloud_build.building_locally().then(|| log_path(&path))
    }

    /// Both adoption and local compilation make runner freshness unknown.
    pub(crate) fn binary_refreshing(&self) -> bool {
        self.cloud_build.running()
    }

    /// Say a rebuild of the cloud build runs, or no longer does.
    pub(crate) fn pretend_rebuilding(&self, running: bool) {
        self.cloud_build.set_running(running);
    }

    /// Rebuild the cloud build at `path`, last changed at `modified`, in
    /// the background when it is older than the hub's executable.
    pub(crate) fn rebuild_binary_if_stale(
        &self,
        path: &std::path::Path,
        modified: std::time::SystemTime,
    ) {
        self.cloud_build.rebuild_if_stale(path, modified);
    }
}
