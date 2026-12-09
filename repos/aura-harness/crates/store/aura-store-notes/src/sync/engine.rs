//! One sync pass of one root.

use super::reconcile::{decide, Action};
use super::{conflict_name, CloudError, RemoteFile, SyncCloud, SyncState};
use crate::atomic::write_atomic;
use crate::error::{io, Result};
use crate::files::digest;
use crate::roots::{Root, Roots};
use crate::trash::Trash;
use crate::tree::walk;
use aura_core_notes::{NotePath, NoteRef};
use std::collections::{BTreeMap, BTreeSet};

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
    /// This device's name, for conflict copies
    pub device: &'a str,
    /// Today (`2026-12-09`), for conflict copies
    pub date: &'a str,
    /// Now, in ms since the epoch
    pub now_ms: u64,
}

/// What a pass did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PassReport {
    /// Files sent up
    pub uploaded: usize,
    /// Files taken down
    pub downloaded: usize,
    /// Cloud files deleted
    pub deleted_remote: usize,
    /// Files moved to the trash because the cloud deleted them
    pub trashed: usize,
    /// Conflict copies made, where they are
    pub conflicts: Vec<NotePath>,
    /// Paths that failed this pass, and why; they are tried again next
    pub failed: Vec<(NotePath, String)>,
}

/// Sync `pass.root` with its library, updating `state` for every path
/// settled.
///
/// # Errors
/// When the cloud's list can't be read; nothing is changed then.
pub fn sync_root(pass: &Pass<'_>, state: &mut SyncState) -> Result<PassReport, CloudError> {
    let remote: BTreeMap<NotePath, String> = pass
        .cloud
        .list(&state.library)?
        .into_iter()
        .map(|RemoteFile { path, hash }| (path, hash))
        .collect();
    let local = local_hashes(pass.root);
    let paths: BTreeSet<NotePath> = remote
        .keys()
        .chain(local.keys())
        .chain(state.base.keys())
        .cloned()
        .collect();
    let mut report = PassReport::default();
    for path in paths {
        let sides = Sides {
            local: local.get(&path).map(String::as_str),
            base: state.base.get(&path).map(String::as_str),
            remote: remote.get(&path).map(String::as_str),
        };
        match settle(pass, &state.library, &path, sides, &mut report) {
            Ok(Some(hash)) => {
                state.base.insert(path, hash);
            }
            Ok(None) => {
                state.base.remove(&path);
            }
            Err(why) => report.failed.push((path, why)),
        }
    }
    Ok(report)
}

#[derive(Clone, Copy)]
struct Sides<'a> {
    local: Option<&'a str>,
    base: Option<&'a str>,
    remote: Option<&'a str>,
}

/// Settle `path`; the hash both sides now hold, `None` when neither has
/// it.
fn settle(
    pass: &Pass<'_>,
    library: &str,
    path: &NotePath,
    sides: Sides<'_>,
    report: &mut PassReport,
) -> Result<Option<String>, String> {
    let cloud = pass.cloud;
    match decide(sides.local, sides.base, sides.remote) {
        Action::Agree => Ok(sides.local.map(str::to_owned)),
        Action::Upload => {
            let bytes = read_local(pass.root, path)?;
            let hash = cloud
                .put(library, path, &bytes, sides.remote)
                .map_err(|e| e.to_string())?;
            report.uploaded += 1;
            Ok(Some(hash))
        }
        Action::Download => {
            let bytes = cloud.get(library, path).map_err(|e| e.to_string())?;
            write_local(pass.root, path, &bytes)?;
            report.downloaded += 1;
            Ok(Some(digest(&bytes)))
        }
        Action::DeleteRemote => {
            let expected = sides.remote.unwrap_or_default();
            cloud
                .delete(library, path, expected)
                .map_err(|e| e.to_string())?;
            report.deleted_remote += 1;
            Ok(None)
        }
        Action::TrashLocal => {
            let note = NoteRef::new(pass.root.id.clone(), path.clone());
            pass.trash
                .trash(pass.roots, &note, pass.now_ms)
                .map_err(|e| e.to_string())?;
            report.trashed += 1;
            Ok(None)
        }
        Action::Conflict => conflict(pass, library, path, sides, report).map(Some),
    }
}

/// Keep this device's file at `path`, the cloud's as a conflict copy
/// beside it, and send this device's up.
fn conflict(
    pass: &Pass<'_>,
    library: &str,
    path: &NotePath,
    sides: Sides<'_>,
    report: &mut PassReport,
) -> Result<String, String> {
    let theirs = pass.cloud.get(library, path).map_err(|e| e.to_string())?;
    let copy = free_copy(pass, path)?;
    write_local(pass.root, &copy, &theirs)?;
    report.conflicts.push(copy);
    let mine = read_local(pass.root, path)?;
    let hash = pass
        .cloud
        .put(library, path, &mine, sides.remote)
        .map_err(|e| e.to_string())?;
    report.uploaded += 1;
    Ok(hash)
}

fn free_copy(pass: &Pass<'_>, path: &NotePath) -> Result<NotePath, String> {
    let name = conflict_name(path.file_name(), pass.device, pass.date);
    let mut candidate = path.with_file_name(&name).map_err(|e| e.to_string())?;
    let mut n = 2;
    while pass
        .root
        .resolve(&candidate)
        .map_err(|e| e.to_string())?
        .exists()
    {
        let numbered = conflict_name(path.file_name(), pass.device, &format!("{} {n}", pass.date));
        candidate = path.with_file_name(&numbered).map_err(|e| e.to_string())?;
        n += 1;
    }
    Ok(candidate)
}

fn local_hashes(root: &Root) -> BTreeMap<NotePath, String> {
    walk(root)
        .into_iter()
        .filter_map(|entry| {
            let bytes = read_local(root, &entry.path).ok()?;
            Some((entry.path, digest(&bytes)))
        })
        .collect()
}

fn read_local(root: &Root, path: &NotePath) -> Result<Vec<u8>, String> {
    let file = root.resolve(path).map_err(|e| e.to_string())?;
    std::fs::read(&file).map_err(|e| format!("reading {path}: {e}"))
}

fn write_local(root: &Root, path: &NotePath, bytes: &[u8]) -> Result<(), String> {
    let file = root.resolve(path).map_err(|e| e.to_string())?;
    let write = || -> Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir).map_err(io("creating", dir))?;
        }
        write_atomic(&file, bytes)
    };
    write().map_err(|e| e.to_string())
}
