//! One sync pass of one root, in textcat's steps: pull, scan, decide,
//! receive, send, keep the cursor.

mod pull;
mod receive;
mod scan;
mod send;

use super::api::MAX_OBJECT_BYTES;
use super::decide::{decide, Action};
use super::{Base, CloudError, Stamp, SyncCloud, SyncState};
use crate::roots::{Root, Roots};
use crate::trash::Trash;
use aura_core_notes::NotePath;
use pull::Remote;
use scan::{LocalFile, Scan};
use std::collections::BTreeSet;

/// What a pass works with.
pub struct Pass<'a> {
    /// The root synced
    pub root: &'a Root,
    /// Every root, for the trash
    pub roots: &'a Roots,
    /// The cloud
    pub cloud: &'a dyn SyncCloud,
    /// Where files the cloud deleted go
    pub trash: &'a Trash,
    /// This device's name, for conflict copies and commits
    pub device: &'a str,
    /// Now, in ms since the epoch
    pub now_ms: u64,
}

/// What a pass did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PassReport {
    /// Files committed to the cloud
    pub uploaded: usize,
    /// Files taken from the cloud
    pub downloaded: usize,
    /// Deletions committed to the cloud
    pub deleted_remote: usize,
    /// Files moved to the trash because the cloud deleted them
    pub trashed: usize,
    /// Conflict copies made, where they are
    pub conflicts: Vec<NotePath>,
    /// Paths that failed this pass, and why; they are tried again
    pub failed: Vec<(NotePath, Failure)>,
    /// Something was left behind (a conflict, `missing_object`, a failed
    /// transfer, a file changed mid-pass): rerun soon
    pub rerun: bool,
    /// The feed was read in full from 0
    pub full_read: bool,
    /// The root's folder is missing, so the library was skipped
    pub root_missing: bool,
}

impl PassReport {
    /// Whether textcat's policy reruns the pass after
    /// [`super::schedule::RERUN_SOON`].
    #[must_use]
    pub const fn rerun_soon(&self) -> bool {
        self.rerun
    }

    fn fail(&mut self, path: &NotePath, why: Failure) {
        if matches!(&why, Failure::Cloud(e) if e.reruns_soon()) {
            self.rerun = true;
        }
        self.failed.push((path.clone(), why));
    }
}

/// Why one path failed in a pass.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Failure {
    /// The cloud refused or lost the call
    #[error(transparent)]
    Cloud(#[from] CloudError),
    /// This device's side: reading, writing, the trash, or a file too
    /// large to send
    #[error("{0}")]
    Local(String),
}

/// One path the pass acts on after deciding.
struct Item {
    path: NotePath,
    action: Action,
    local: Option<LocalFile>,
    remote_version: u32,
    remote_hash: Option<String>,
    /// For a conflict: its copy is written, so this device's file can go
    copied: bool,
}

/// Sync `pass.root` with its library, updating `state` for every path
/// settled. A missing root folder skips the library.
///
/// # Errors
/// When a call fails in a way that fails every call
/// ([`CloudError::ends_pass`]: signed out, the library gone, offline).
/// Paths settled before it keep their new base; the cursor doesn't move.
pub fn sync_root(pass: &Pass<'_>, state: &mut SyncState) -> Result<PassReport, CloudError> {
    let mut report = PassReport::default();
    let scan = if pass.root.dir.is_dir() {
        scan::scan(pass.root, &state.base)
    } else {
        None
    };
    let Some(scan) = scan else {
        report.root_missing = true;
        return Ok(report);
    };
    let remote = pull::pull(pass.cloud, state, pass.now_ms)?;
    report.full_read = remote.full;
    let mut items = plan(pass.root, &remote, &scan, state, &mut report);
    let received = receive::receive(pass, &mut items, state, &mut report)?;
    send::send(pass, &items, state, &mut report)?;
    // A download left behind holds the cursor, so the rerun's feed still
    // carries it.
    if received {
        state.cursor = state.cursor.max(remote.cursor);
        if remote.full {
            state.last_full_ms = pass.now_ms;
        }
    }
    Ok(report)
}

/// Decide every path; settle those that need no transfer, and return
/// the rest.
fn plan(
    root: &Root,
    remote: &Remote,
    scan: &Scan,
    state: &mut SyncState,
    report: &mut PassReport,
) -> Vec<Item> {
    let paths: BTreeSet<NotePath> = remote
        .entries
        .keys()
        .chain(scan.files.keys())
        .chain(&scan.too_large)
        .chain(state.base.keys())
        .cloned()
        .collect();
    let mut items = Vec::new();
    for path in paths {
        if passed_over(root, scan, &path, report) {
            continue;
        }
        let base = state.base.get(&path);
        let side = remote.side(&path, base);
        let local = scan.files.get(&path).cloned();
        let action = decide(
            base.map(|b| (b.version, b.sha256.as_deref())),
            local.as_ref().map(|l| l.sha256.as_str()),
            side.as_ref().map(|(v, h)| (*v, h.as_deref())),
        );
        let (remote_version, remote_hash) = side.clone().unwrap_or((0, None));
        let item = Item {
            path,
            action,
            local,
            remote_version,
            remote_hash,
            copied: false,
        };
        if matches!(action, Action::Keep | Action::Adopt) {
            settle_quietly(&item, side.is_some(), state);
        } else {
            items.push(item);
        }
    }
    items
}

/// Whether the pass leaves `path` alone, as textcat does: it couldn't be
/// read, it is too large for the cloud, or it is on disk but the scan
/// doesn't walk it (a dot-file, a skipped folder). None of those is a
/// deletion.
fn passed_over(root: &Root, scan: &Scan, path: &NotePath, report: &mut PassReport) -> bool {
    if scan.skips(path) {
        report.fail(path, Failure::Local(format!("{path} couldn't be read")));
        return true;
    }
    if scan.is_too_large(path) {
        let why = format!("{path} is over the cloud's limit of {MAX_OBJECT_BYTES} bytes");
        report.fail(path, Failure::Local(why));
        return true;
    }
    !scan.files.contains_key(path)
        && root
            .resolve(path)
            .map_or(true, |file| file.symlink_metadata().is_ok())
}

/// Record a path both sides already agree on.
fn settle_quietly(item: &Item, has_row: bool, state: &mut SyncState) {
    if !has_row && item.local.is_none() {
        state.base.remove(&item.path);
        return;
    }
    let hash = match item.action {
        Action::Keep => item.local.as_ref().map(|l| l.sha256.clone()),
        _ => item.remote_hash.clone(),
    };
    let base = Base {
        version: item.remote_version,
        sha256: hash,
        local: item.local.as_ref().map(|l| l.stamp),
    };
    state.base.insert(item.path.clone(), base);
}

/// Whether the file at `path` still has the stamp the scan saw (`None`:
/// still absent).
fn unchanged_since_scan(root: &Root, path: &NotePath, scanned: Option<Stamp>) -> bool {
    root.resolve(path)
        .is_ok_and(|file| Stamp::of(&file) == scanned)
}

fn local_failure(error: impl std::fmt::Display) -> Failure {
    Failure::Local(error.to_string())
}
