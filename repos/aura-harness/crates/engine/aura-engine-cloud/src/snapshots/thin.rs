//! What a build on the project's last snapshot uploads: only the commits
//! that snapshot lacks, as a bundle needing its commit, or nothing when it
//! has them all, instead of the project's whole history (55 MiB and about
//! a minute of upload for aura-harness).
//!
//! Only a build from `origin`'s target is shipped so: its bundle carries
//! the target's ref, which the builder's workspace keeps. A build from
//! HEAD or the start commit (no `origin` yet) uploads the whole history,
//! as does one whose thin bundle can't be made. A thin bundle the builder
//! can't take (its prerequisite missing) fails the warm build, which is
//! then made on the base with the whole history.

use std::path::Path;

use crate::boot::{human_bytes, BootReporter, BootStage};
use crate::delta::{self, BuildSource, HistoryBundle};
use crate::error::CloudResult;
use crate::workspace;

/// The commits a build on a snapshot at `since` needs.
#[derive(Clone)]
pub(super) struct Thin {
    /// The snapshot's commit, which the builder's workspace has.
    since: String,
    /// A bundle of the commits it lacks; `None` when it has them all.
    bundle: Option<Vec<u8>>,
}

/// What a builder gets of the project's history.
pub(super) enum Shipped {
    /// The whole history.
    Full,
    /// A bundle of the commits its snapshot lacks.
    Thin(Vec<u8>),
    /// Nothing: its snapshot has every commit.
    Nothing,
}

impl Shipped {
    /// The bundle uploaded, `full` being the whole history's.
    pub(super) fn bytes(self, full: Vec<u8>) -> Option<Vec<u8>> {
        match self {
            Self::Full => Some(full),
            Self::Thin(bytes) => Some(bytes),
            Self::Nothing => None,
        }
    }
}

impl Thin {
    /// The script that moves the workspace of a builder made from a
    /// snapshot at `commit` to `history`'s commit, and what it uploads;
    /// `None` when this was made against another commit.
    pub(super) fn update(
        &self,
        commit: Option<&str>,
        history: &HistoryBundle,
    ) -> CloudResult<Option<(String, Shipped)>> {
        if commit != Some(self.since.as_str()) {
            return Ok(None);
        }
        let (to, upstream) = (history.commit.as_str(), history.upstream.as_deref());
        Ok(Some(match &self.bundle {
            Some(bytes) => (
                workspace::update_snapshot(to, upstream)?,
                Shipped::Thin(bytes.clone()),
            ),
            None => (
                workspace::update_snapshot_in_place(to, upstream)?,
                Shipped::Nothing,
            ),
        }))
    }
}

/// The commits of `from` a snapshot at `since` lacks, bundled off the
/// async runtime and shown on `boot`; `None` when `from` isn't `origin`'s
/// target or the bundle can't be made (the whole history goes then).
pub(super) async fn thin_history(
    dir: &Path,
    from: &BuildSource,
    since: &str,
    boot: &BootReporter,
) -> Option<Thin> {
    let upstream = from.upstream.clone().filter(|_| !from.start)?;
    let (dir, since_owned) = (dir.to_path_buf(), since.to_string());
    let bundled = boot
        .wait(
            BootStage::Snapshot,
            "bundling the project's commits since its last snapshot",
            None,
            tokio::task::spawn_blocking(move || {
                delta::bundle_since_rev(&dir, &upstream, &since_owned)
            }),
        )
        .await;
    let short: String = since.chars().take(12).collect();
    match bundled {
        Ok(Ok(bundle)) => {
            let said = bundle.as_ref().map_or_else(
                || format!("no commits since {short}, nothing uploaded"),
                |bytes| format!("{} since {short}", human_bytes(bytes.len() as u64)),
            );
            boot.fact("history", said);
            Some(Thin {
                since: since.to_string(),
                bundle,
            })
        }
        Ok(Err(err)) => {
            tracing::warn!(error = %err, "could not bundle the commits since the last snapshot; uploading the whole history");
            None
        }
        Err(err) => {
            tracing::warn!(error = %err, "bundling the commits since the last snapshot stopped; uploading the whole history");
            None
        }
    }
}
