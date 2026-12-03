//! Starting from a project's last snapshot while its next one builds.
//!
//! When only the project's lockfiles changed since its last snapshot, a
//! start doesn't wait for a new one: its machine is made from the last
//! one (the commits since come over as on any start, and its first build
//! is incremental), and the next snapshot builds in the background on
//! the last one, keeping its build output. One background build per
//! project at a time; one that failed for the code at the same commit is
//! not built again. The project's gate is held to choose and, by the
//! background build, to store what it built, never while it builds.

use std::path::Path;
use std::sync::Arc;

use super::fingerprint::toolchain_files;
use super::project::Wanted;
use super::why::not_on_boxd;
use super::{project_fingerprint_at, SnapshotBuilder, SnapshotRecord};
use crate::boot::{BootReporter, BootStage};
use crate::boxd::CALL_TIMEOUT;
use crate::delta;
use crate::error::{CloudError, CloudResult};

impl SnapshotBuilder {
    /// Why boxd can't start machines from `record`, from what it says of
    /// it; `None` when it has a ready version, even while a newer one is
    /// being saved ([`SnapshotInfo::has_ready_version`](crate::provider::SnapshotInfo::has_ready_version)).
    pub(super) async fn missing_on_boxd(
        &self,
        record: &SnapshotRecord,
        boot: &BootReporter,
    ) -> CloudResult<Option<String>> {
        let found = boot
            .wait(
                BootStage::Snapshot,
                format!("boxd is looking up snapshot {}", record.name),
                Some(CALL_TIMEOUT),
                self.provider.snapshot(&record.name),
            )
            .await?;
        Ok(not_on_boxd(&record.name, found.as_ref()))
    }

    /// Whether `last`, the project's last snapshot, can stand in for
    /// `wanted` and be built on: it holds what a build of `wanted` would
    /// but for the lockfiles (built on this base with this build, at a
    /// commit here with these toolchain files), and boxd has it ready.
    pub(super) async fn fit_to_start_from(
        &self,
        last: &SnapshotRecord,
        wanted: &Wanted,
        boot: &BootReporter,
    ) -> CloudResult<bool> {
        let Some(commit) = last.commit.clone() else {
            return Ok(false);
        };
        let dir = wanted.project_dir.clone();
        let (fingerprint, to) = (last.fingerprint.clone(), wanted.from.commit.clone());
        let (base, command) = (wanted.base.fingerprint.clone(), wanted.command.clone());
        let same = tokio::task::spawn_blocking(move || {
            delta::has_commit(&dir, &commit)
                && project_fingerprint_at(&dir, &commit, &base, &command) == fingerprint
                && same_toolchain(&dir, &commit, &to)
        })
        .await
        .map_err(|err| CloudError::io("compare snapshot sources", std::io::Error::other(err)))?;
        if !same {
            return Ok(false);
        }
        Ok(self.missing_on_boxd(last, boot).await?.is_none())
    }

    /// Start from `last` (fit for it, [`Self::fit_to_start_from`]) while
    /// `wanted` builds in the background, unless it builds already or
    /// failed for the code at this commit before. Says so on `boot`.
    pub(super) fn start_from_last(
        self: &Arc<Self>,
        last: SnapshotRecord,
        wanted: Wanted,
        boot: &BootReporter,
    ) -> SnapshotRecord {
        let shown = format!(
            "{} v{}, the lockfiles changed since",
            last.name, last.version
        );
        let failed =
            self.failed_before(&wanted.project_id, &wanted.fingerprint, &wanted.from.commit);
        let said = match failed {
            Some(error) => {
                let short: String = wanted.from.commit.chars().take(12).collect();
                format!("{shown}: starting from it, as the build at {short} failed: {error}")
            }
            None => {
                if self.mark_rebuilding(&wanted.project_id) {
                    self.rebuild_in_background(last.clone(), wanted);
                }
                format!("{shown}: starting from it while a new one builds in the background")
            }
        };
        boot.fact("snapshot", said);
        last
    }

    /// Build `wanted` on `last` in a task of its own, then store it and
    /// clear the project's mark under its gate.
    fn rebuild_in_background(self: &Arc<Self>, last: SnapshotRecord, wanted: Wanted) {
        let this = Arc::clone(self);
        let span = tracing::info_span!(
            "snapshot_build",
            snapshot = %crate::names::project_snapshot(&wanted.project_id),
            background = true
        );
        let task = async move {
            let project = wanted.project_id.clone();
            tracing::info!(%project, from = %last.name, "building the next project snapshot in the background");
            let boot = BootReporter::none();
            let outcome = match this.project_source(&wanted, last.crates, &boot).await {
                Ok(source) => this.build_project_on(&project, source, &last, &boot).await,
                Err(err) => Err(err),
            };
            let gate = this.gate(&project);
            let _held = gate.lock.lock().await;
            let built = (wanted.fingerprint.as_str(), wanted.from.commit.as_str());
            this.remember_build(&project, built, &outcome);
            let stored = match outcome {
                Ok(record) => this.store(&project, record.clone()).await.map(|()| record),
                Err(err) => Err(err),
            };
            match stored {
                Ok(record) => {
                    tracing::info!(%project, snapshot = %record.name, version = record.version, warm = record.warm, "the next project snapshot is ready");
                }
                Err(err) => {
                    tracing::warn!(%project, error = %err, "the next project snapshot failed to build; starts keep using the last one");
                }
            }
            this.done_rebuilding(&project);
        };
        tokio::spawn(tracing::Instrument::instrument(task, span));
    }

    /// Mark `project_id` as building in the background; false when it
    /// already is.
    fn mark_rebuilding(&self, project_id: &str) -> bool {
        self.rebuilding
            .send_if_modified(|building| building.insert(project_id.to_string()))
    }

    fn done_rebuilding(&self, project_id: &str) {
        self.rebuilding.send_modify(|building| {
            building.remove(project_id);
        });
    }

    /// Wait until `project_id`'s snapshot builds in the background no
    /// more.
    #[cfg(test)]
    pub(crate) async fn rebuilt(&self, project_id: &str) {
        let mut building = self.rebuilding.subscribe();
        let _ = building
            .wait_for(|building| !building.contains(project_id))
            .await;
    }
}

/// Whether `dir`'s toolchain files are the same at commits `a` and `b`
/// (blocking).
fn same_toolchain(dir: &Path, a: &str, b: &str) -> bool {
    toolchain_files(dir)
        .iter()
        .all(|file| delta::file_at(dir, a, file) == delta::file_at(dir, b, file))
}
