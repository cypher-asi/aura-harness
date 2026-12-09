//! Step 5, receive: take what the cloud changed. Downloads and conflict
//! copies fetch their objects through download-urls, a few GETs at once,
//! each checked against its hash; tombstones move files to the trash.

use super::{local_failure, unchanged_since_scan, Failure, Item, Pass, PassReport};
use crate::atomic::write_atomic;
use crate::error::io;
use crate::sync::api::{MAX_ITEMS_PER_REQUEST, PARALLEL_TRANSFERS};
use crate::sync::decide::Action;
use crate::sync::naming::{conflict_name, sha256_hex, utc_minute};
use crate::sync::wire::DownloadTarget;
use crate::sync::{Base, CloudError, Stamp, SyncState};
use aura_core_notes::{NotePath, NoteRef};
use std::collections::BTreeSet;

/// Receive every download, conflict and tombstone of `items`. Returns
/// whether all of them were taken.
pub(super) fn receive(
    pass: &Pass<'_>,
    items: &mut [Item],
    state: &mut SyncState,
    report: &mut PassReport,
) -> Result<bool, CloudError> {
    let mut all = true;
    let wanted: BTreeSet<String> = items
        .iter()
        .filter(|item| matches!(item.action, Action::Download | Action::Conflict))
        .filter_map(|item| item.remote_hash.clone())
        .collect();
    let wanted: Vec<String> = wanted.into_iter().collect();
    for chunk in wanted.chunks(MAX_ITEMS_PER_REQUEST) {
        all &= fetch_chunk(pass, chunk, items, state, report)?;
    }
    for item in items
        .iter()
        .filter(|item| item.action == Action::TrashLocal)
    {
        all &= trash(pass, item, state, report);
    }
    Ok(all)
}

/// Fetch the objects of `hashes` and apply each to the items needing it.
fn fetch_chunk(
    pass: &Pass<'_>,
    hashes: &[String],
    items: &mut [Item],
    state: &mut SyncState,
    report: &mut PassReport,
) -> Result<bool, CloudError> {
    let targets = match pass.cloud.download_urls(hashes) {
        Ok(targets) => targets,
        Err(error) if error.ends_pass() => return Err(error),
        Err(error) => {
            for hash in hashes {
                fail_hash(items, hash, &Failure::Cloud(error.clone()), report);
            }
            return Ok(false);
        }
    };
    let mut all = true;
    for hash in hashes {
        if !targets.iter().any(|target| &target.sha256 == hash) {
            let missing = CloudError::MissingObject(hash.clone());
            fail_hash(items, hash, &Failure::Cloud(missing), report);
            all = false;
        }
    }
    for group in targets.chunks(PARALLEL_TRANSFERS) {
        all &= fetch_group(pass, group, items, state, report);
    }
    Ok(all)
}

fn fetch_group(
    pass: &Pass<'_>,
    group: &[DownloadTarget],
    items: &mut [Item],
    state: &mut SyncState,
    report: &mut PassReport,
) -> bool {
    let mut all = true;
    for (target, blob) in group.iter().zip(pass.cloud.get_blobs(group)) {
        let checked = blob.and_then(|bytes| {
            if sha256_hex(&bytes) == target.sha256 {
                Ok(bytes)
            } else {
                Err(CloudError::Transfer(format!(
                    "{} didn't match",
                    target.sha256
                )))
            }
        });
        match checked {
            Ok(bytes) => {
                for item in items.iter_mut() {
                    if item.remote_hash.as_deref() == Some(target.sha256.as_str()) {
                        all &= apply(pass, item, &bytes, state, report);
                    }
                }
            }
            Err(error) => {
                fail_hash(items, &target.sha256, &Failure::Cloud(error), report);
                all = false;
            }
        }
    }
    all
}

fn fail_hash(items: &[Item], hash: &str, why: &Failure, report: &mut PassReport) {
    for item in items {
        let wants = matches!(item.action, Action::Download | Action::Conflict);
        if wants && item.remote_hash.as_deref() == Some(hash) {
            report.fail(&item.path, why.clone());
            report.rerun = true;
        }
    }
}

/// Apply the cloud's `bytes` to `item`; whether it was taken.
fn apply(
    pass: &Pass<'_>,
    item: &mut Item,
    bytes: &[u8],
    state: &mut SyncState,
    report: &mut PassReport,
) -> bool {
    let result = match item.action {
        Action::Download => download(pass, item, bytes, state, report),
        Action::Conflict => copy(pass, item, bytes, state, report),
        _ => return true,
    };
    match result {
        Ok(taken) => taken,
        Err(why) => {
            report.fail(&item.path, why);
            report.rerun = true;
            false
        }
    }
}

fn download(
    pass: &Pass<'_>,
    item: &Item,
    bytes: &[u8],
    state: &mut SyncState,
    report: &mut PassReport,
) -> Result<bool, Failure> {
    let scanned = item.local.as_ref().map(|local| local.stamp);
    if !unchanged_since_scan(pass.root, &item.path, scanned) {
        report.rerun = true;
        return Ok(false);
    }
    let stamp = write_local(pass, &item.path, bytes)?;
    let base = Base {
        version: item.remote_version,
        sha256: item.remote_hash.clone(),
        local: stamp,
    };
    state.base.insert(item.path.clone(), base);
    report.downloaded += 1;
    Ok(true)
}

/// Write the cloud's side of a conflict beside this device's file; that
/// file then goes up over the cloud's version.
fn copy(
    pass: &Pass<'_>,
    item: &mut Item,
    bytes: &[u8],
    state: &mut SyncState,
    report: &mut PassReport,
) -> Result<bool, Failure> {
    let copy = free_copy(pass, &item.path, bytes)?;
    if let Some(copy) = &copy.fresh {
        write_local(pass, copy, bytes)?;
    }
    let base = Base {
        version: item.remote_version,
        sha256: item.remote_hash.clone(),
        local: None,
    };
    state.base.insert(item.path.clone(), base);
    report.conflicts.push(copy.path);
    item.copied = true;
    report.rerun = true;
    Ok(true)
}

struct Copy {
    path: NotePath,
    /// Set when the copy is still to be written
    fresh: Option<NotePath>,
}

/// Where the cloud's `bytes` of `path` go: the first free conflict name,
/// or one already holding the same bytes (a pass cut short wrote it).
fn free_copy(pass: &Pass<'_>, path: &NotePath, bytes: &[u8]) -> Result<Copy, Failure> {
    let minute = utc_minute(pass.now_ms);
    for n in 1..=1000 {
        let name = conflict_name(path.file_name(), pass.device, &minute, n);
        let candidate = path.with_file_name(&name).map_err(local_failure)?;
        let file = pass.root.resolve(&candidate).map_err(local_failure)?;
        match std::fs::read(&file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Copy {
                    fresh: Some(candidate.clone()),
                    path: candidate,
                })
            }
            Ok(held) if held == bytes => {
                return Ok(Copy {
                    path: candidate,
                    fresh: None,
                })
            }
            _ => {}
        }
    }
    Err(Failure::Local(format!(
        "no free conflict name beside {path}"
    )))
}

/// Move a file the cloud deleted to the trash; whether it went.
fn trash(pass: &Pass<'_>, item: &Item, state: &mut SyncState, report: &mut PassReport) -> bool {
    let scanned = item.local.as_ref().map(|local| local.stamp);
    if !unchanged_since_scan(pass.root, &item.path, scanned) {
        report.rerun = true;
        return false;
    }
    let note = NoteRef::new(pass.root.id.clone(), item.path.clone());
    if let Err(error) = pass.trash.trash(pass.roots, &note, pass.now_ms) {
        // Never deleted outright: the file stays and is tried again.
        report.fail(&item.path, local_failure(error));
        report.rerun = true;
        return false;
    }
    let base = Base {
        version: item.remote_version,
        sha256: None,
        local: None,
    };
    state.base.insert(item.path.clone(), base);
    report.trashed += 1;
    true
}

/// Write `bytes` at `path` atomically; the file's stamp after.
fn write_local(pass: &Pass<'_>, path: &NotePath, bytes: &[u8]) -> Result<Option<Stamp>, Failure> {
    let file = pass.root.resolve(path).map_err(local_failure)?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)
            .map_err(io("creating", dir))
            .map_err(local_failure)?;
    }
    write_atomic(&file, bytes).map_err(local_failure)?;
    Ok(Stamp::of(&file))
}
