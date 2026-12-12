//! Light snapshots: a start that no snapshot can host (a first build, a
//! new base, a snapshot boxd lost) waits only for the project cloned and
//! its crates fetched, not compiled, which takes minutes where the full
//! build of a large project takes tens of them. The full build then runs
//! in the background on the light snapshot ([`Next::Warm`]), and replaces
//! it when done; a member that starts from the light one compiles what it
//! needs itself, with every crate already downloaded.
//!
//! Only the default Cargo build is split so: a command the user gave, or
//! a default build that runs no cargo (`npm ci`), is built in full while
//! the start waits, as a command we don't write can't be cut in two.
//!
//! A light record whose full build isn't running is finished by the next
//! start that reuses it (a hub that closed mid-build, say), unless that
//! build failed for the code at the same commit.

use std::sync::Arc;

use super::fingerprint::fetch_command_at;
use super::project::{ProjectSource, Wanted};
use super::reuse::Next;
use super::{SnapshotBuilder, SnapshotRecord};
use crate::boot::BootReporter;
use crate::error::{CloudError, CloudResult};

impl SnapshotBuilder {
    /// The source of a light build of `wanted`, when it may be built
    /// light: light-first on and its default build a Cargo one. A build on
    /// the base is expected to compile about `crates`.
    pub(super) async fn light_source(
        &self,
        wanted: &Wanted,
        crates: Option<u64>,
        boot: &BootReporter,
    ) -> CloudResult<Option<ProjectSource>> {
        if !self.light_first || !wanted.default {
            return Ok(None);
        }
        let dir = wanted.project_dir.clone();
        let commit = wanted.from.commit.clone();
        let fetch = tokio::task::spawn_blocking(move || fetch_command_at(&dir, &commit))
            .await
            .map_err(|err| CloudError::io("find the fetch command", std::io::Error::other(err)))?;
        let Some(fetch) = fetch else {
            return Ok(None);
        };
        let source = self.project_source(wanted, crates, boot).await?;
        Ok(Some(source.light(fetch)))
    }

    /// Build `light`'s full snapshot for `wanted` in the background, on
    /// it, unless that builds already or failed for the code at this
    /// commit. Says which on `boot`.
    pub(super) fn finish_light(
        self: &Arc<Self>,
        light: &SnapshotRecord,
        wanted: Wanted,
        boot: &BootReporter,
    ) {
        let failed =
            self.failed_before(&wanted.project_id, &wanted.fingerprint, &wanted.from.commit);
        if let Some(error) = failed {
            boot.fact(
                "full build",
                format!("not retried at this commit, it failed: {error}"),
            );
            return;
        }
        if self.mark_rebuilding(&wanted.project_id) {
            tracing::info!(project = %wanted.project_id, snapshot = %light.name, "a light snapshot's full build starts in the background");
            self.rebuild_in_background(light.clone(), wanted, Next::Warm);
        }
        boot.fact(
            "full build",
            "running in the background; the member compiles what it needs meanwhile",
        );
    }
}
