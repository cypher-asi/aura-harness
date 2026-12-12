//! Starting from a project's last snapshot while its next one builds.
//!
//! When the project's last snapshot can still host a member (built on
//! the current base, at a commit this checkout has, and ready on boxd), a
//! start doesn't wait for a new one, whatever else changed: lockfiles,
//! the build command, the projects under `repos/` or the toolchain. Its
//! machine is made from the last one (the commits since come over as on
//! any start, and its first build compiles what changed), and the next
//! snapshot builds in the background: on the last one, keeping its build
//! output ([`Next::Warm`]), while the toolchain files are the same and
//! the warm builds in a row allow it; on the base otherwise
//! ([`Next::Base`]). One background build per project at a time; one that
//! failed for the code at the same commit is not built again. The
//! project's gate is held to choose and, by the background build, to
//! store what it built, never while it builds.

use std::path::Path;
use std::sync::Arc;

use super::fingerprint::toolchain_files;
use super::project::{Wanted, MAX_WARM_BUILDS};
use super::thin::thin_history;
use super::why::not_on_boxd;
use super::why::BASE;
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
    /// `wanted` while it builds, and how the next one builds when it can:
    /// `None` when it was built on another base, at a commit this checkout
    /// lacks, or boxd has it no more.
    pub(super) async fn fit_to_start_from(
        &self,
        last: &SnapshotRecord,
        wanted: &Wanted,
        boot: &BootReporter,
    ) -> CloudResult<Option<Next>> {
        let Some(commit) = last.commit.clone() else {
            return Ok(None);
        };
        let dir = wanted.project_dir.clone();
        let last_owned = last.clone();
        let (to, base) = (wanted.from.commit.clone(), wanted.base.fingerprint.clone());
        let command = wanted.command.clone();
        let fit = tokio::task::spawn_blocking(move || {
            if !delta::has_commit(&dir, &commit)
                || !same_base(&dir, &commit, &last_owned, &base, &command)
            {
                return None;
            }
            let warm = last_owned.warm < MAX_WARM_BUILDS && same_toolchain(&dir, &commit, &to);
            Some(if warm { Next::Warm } else { Next::Base })
        })
        .await
        .map_err(|err| CloudError::io("compare snapshot sources", std::io::Error::other(err)))?;
        let Some(next) = fit else {
            return Ok(None);
        };
        Ok(self
            .missing_on_boxd(last, boot)
            .await?
            .is_none()
            .then_some(next))
    }

    /// Start from `last` (fit for it, [`Self::fit_to_start_from`]) while
    /// `wanted` builds in the background as `next` says, unless it builds
    /// already or failed for the code at this commit before. Says so on
    /// `boot`, with `reason`, what changed since `last`.
    pub(super) fn start_from_last(
        self: &Arc<Self>,
        last: SnapshotRecord,
        wanted: Wanted,
        (next, reason): (Next, &str),
        boot: &BootReporter,
    ) -> SnapshotRecord {
        let shown = format!("{} v{} ({reason})", last.name, last.version);
        let failed =
            self.failed_before(&wanted.project_id, &wanted.fingerprint, &wanted.from.commit);
        let said = match failed {
            Some(error) => {
                let short: String = wanted.from.commit.chars().take(12).collect();
                format!("{shown}: starting from it, as the build at {short} failed: {error}")
            }
            None => {
                if self.mark_rebuilding(&wanted.project_id) {
                    self.rebuild_in_background(last.clone(), wanted, next);
                }
                format!("{shown}: starting from it while a new one builds in the background")
            }
        };
        boot.fact("snapshot", said);
        last
    }

    /// Build `wanted` as `next` says (on `last` or on the base) in a task
    /// of its own, then store it and clear the project's mark under its
    /// gate.
    pub(super) fn rebuild_in_background(
        self: &Arc<Self>,
        last: SnapshotRecord,
        wanted: Wanted,
        next: Next,
    ) {
        let this = Arc::clone(self);
        let span = tracing::info_span!(
            "snapshot_build",
            snapshot = %crate::names::project_snapshot(&wanted.project_id),
            background = true
        );
        let task = async move {
            let project = wanted.project_id.clone();
            tracing::info!(%project, from = %last.name, ?next, "building the next project snapshot in the background");
            let outcome = this.background_build(&last, &wanted, next).await;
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

    /// The background build of `wanted`, on `last` or on the base.
    async fn background_build(
        &self,
        last: &SnapshotRecord,
        wanted: &Wanted,
        next: Next,
    ) -> CloudResult<SnapshotRecord> {
        let boot = BootReporter::none();
        let project = wanted.project_id.as_str();
        let source = self.project_source(wanted, last.crates, &boot).await?;
        match next {
            Next::Warm => {
                let thin = match last.commit.as_deref() {
                    Some(since) => {
                        thin_history(&wanted.project_dir, &wanted.from, since, &boot).await
                    }
                    None => None,
                };
                let source = source.with_thin(thin);
                self.build_project_on(project, source, last, &boot).await
            }
            Next::Base => self.build_project_retried(project, source, &boot).await,
        }
    }

    /// Mark `project_id` as building in the background; false when it
    /// already is.
    pub(super) fn mark_rebuilding(&self, project_id: &str) -> bool {
        self.rebuilding
            .send_if_modified(|building| building.insert(project_id.to_string()))
    }

    fn done_rebuilding(&self, project_id: &str) {
        self.rebuilding.send_modify(|building| {
            building.remove(project_id);
        });
    }

    /// Wait until `project_id`'s snapshot builds in the background no
    /// more, however it ended (tests and live measurements).
    #[doc(hidden)]
    pub async fn rebuilt(&self, project_id: &str) {
        let mut building = self.rebuilding.subscribe();
        let _ = building
            .wait_for(|building| !building.contains(project_id))
            .await;
    }
}

/// How a project's next snapshot builds while starts use its last one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Next {
    /// On the last one, keeping its build output.
    Warm,
    /// On the base: the toolchain changed, or the last one was built on
    /// too many times in a row.
    Base,
}

/// Whether `last`, at `commit` in `dir`, was built on the base `base`.
/// A record from before records kept what they were made of passes only
/// when it holds what `command` on `base` would build but for the
/// lockfiles, as before (blocking).
fn same_base(dir: &Path, commit: &str, last: &SnapshotRecord, base: &str, command: &str) -> bool {
    match last.parts.as_ref().and_then(|parts| parts.get(BASE)) {
        Some(built_on) => built_on == base,
        None => project_fingerprint_at(dir, commit, base, command) == last.fingerprint,
    }
}

/// Whether `dir`'s toolchain files are the same at commits `a` and `b`
/// (blocking).
fn same_toolchain(dir: &Path, a: &str, b: &str) -> bool {
    toolchain_files(dir)
        .iter()
        .all(|file| delta::file_at(dir, a, file) == delta::file_at(dir, b, file))
}
