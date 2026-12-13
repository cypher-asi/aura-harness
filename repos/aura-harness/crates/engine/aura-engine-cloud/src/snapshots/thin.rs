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
//!
//! Every whole-history upload says why ([`Full`]): `build_project` logs
//! it with the bytes sent, so a large upload can be traced afterwards.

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

/// Why a builder gets the project's whole history instead of only the
/// commits its snapshot lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Full {
    /// A build on the base: its builder has none of the history.
    OnBase,
    /// A build resumed on the builder a closed hub left.
    Resumed,
    /// The last snapshot records no commit to bundle the new ones since.
    NoSnapshotCommit,
    /// The build is from HEAD, not `origin`'s target.
    NoUpstream,
    /// The build is from the start commit of a project with no commit yet.
    StartCommit,
    /// The bundle of the commits since the last snapshot failed or stopped.
    BundleFailed,
    /// The commits were bundled since another commit than the builder's
    /// snapshot has.
    OtherCommit,
    /// No commits since the last snapshot were bundled for this build.
    NotBundled,
}

impl Full {
    /// The reason as logged: one stable word to search for.
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::OnBase => "on_base",
            Self::Resumed => "resumed",
            Self::NoSnapshotCommit => "no_snapshot_commit",
            Self::NoUpstream => "no_upstream",
            Self::StartCommit => "start_commit",
            Self::BundleFailed => "bundle_failed",
            Self::OtherCommit => "other_commit",
            Self::NotBundled => "not_bundled",
        }
    }
}

/// What a builder gets of the project's history.
pub(super) enum Shipped {
    /// The whole history, for this reason.
    Full(Full),
    /// A bundle of the commits its snapshot lacks.
    Thin(Vec<u8>),
    /// Nothing: its snapshot has every commit.
    Nothing,
}

impl Shipped {
    /// The bundle uploaded, `full` being the whole history's.
    pub(super) fn bytes(self, full: Vec<u8>) -> Option<Vec<u8>> {
        match self {
            Self::Full(_) => Some(full),
            Self::Thin(bytes) => Some(bytes),
            Self::Nothing => None,
        }
    }
}

impl Thin {
    /// The script that moves the workspace of a builder made from a
    /// snapshot at `commit` to `history`'s commit, and what it uploads;
    /// [`Full::OtherCommit`] when this was made against another commit.
    pub(super) fn update(
        &self,
        commit: Option<&str>,
        history: &HistoryBundle,
    ) -> CloudResult<Result<(String, Shipped), Full>> {
        if commit != Some(self.since.as_str()) {
            return Ok(Err(Full::OtherCommit));
        }
        let (to, upstream) = (history.commit.as_str(), history.upstream.as_deref());
        Ok(Ok(match &self.bundle {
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

/// The upstream ref and snapshot commit a thin bundle of `from` is made
/// from, `since` being the last snapshot's commit; why the whole history
/// goes instead when it can't be.
pub(super) fn thin_from<'a>(
    from: &'a BuildSource,
    since: Option<&'a str>,
) -> Result<(&'a str, &'a str), Full> {
    let since = since.ok_or(Full::NoSnapshotCommit)?;
    if from.start {
        return Err(Full::StartCommit);
    }
    let upstream = from.upstream.as_deref().ok_or(Full::NoUpstream)?;
    Ok((upstream, since))
}

/// The commits of `from` a snapshot at `since` lacks, bundled off the
/// async runtime and shown on `boot`; why the whole history goes instead
/// when `from` isn't `origin`'s target or the bundle can't be made.
pub(super) async fn thin_history(
    dir: &Path,
    from: &BuildSource,
    since: Option<&str>,
    boot: &BootReporter,
) -> Result<Thin, Full> {
    let (upstream, since) = thin_from(from, since)?;
    let (dir, upstream, since_owned) = (dir.to_path_buf(), upstream.to_string(), since.to_string());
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
            Ok(Thin {
                since: since.to_string(),
                bundle,
            })
        }
        Ok(Err(err)) => {
            tracing::warn!(error = %err, "could not bundle the commits since the last snapshot; uploading the whole history");
            Err(Full::BundleFailed)
        }
        Err(err) => {
            tracing::warn!(error = %err, "bundling the commits since the last snapshot stopped; uploading the whole history");
            Err(Full::BundleFailed)
        }
    }
}
