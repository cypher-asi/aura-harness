//! Step 6, send: announce the objects through upload-urls, PUT those the
//! cloud lacks a few at once (each file hashed again first), then commit
//! every upload and deletion in batches.

use super::{local_failure, Failure, Item, Pass, PassReport};
use crate::sync::api::{MAX_ITEMS_PER_REQUEST, MAX_OBJECT_BYTES, PARALLEL_TRANSFERS};
use crate::sync::decide::Action;
use crate::sync::naming::sha256_hex;
use crate::sync::wire::{CommitEntry, CommitResult, ObjectRef, UploadTarget};
use crate::sync::{Base, CloudError, Stamp, SyncState};
use aura_core_notes::NotePath;
use std::collections::{BTreeSet, HashMap};

/// One path going up.
struct Outgoing<'a> {
    path: &'a NotePath,
    base_version: u32,
    /// The hash and stamp sent; `None` for a deletion
    file: Option<(&'a str, Stamp)>,
}

/// Send every upload, conflict and deletion of `items`.
pub(super) fn send(
    pass: &Pass<'_>,
    items: &[Item],
    state: &mut SyncState,
    report: &mut PassReport,
) -> Result<(), CloudError> {
    let outgoing = outgoing(items, report);
    let failed = upload_objects(pass, &outgoing, report)?;
    let entries: Vec<&Outgoing<'_>> = outgoing
        .iter()
        .filter(|out| out.file.is_none_or(|(hash, _)| !failed.contains(hash)))
        .collect();
    for chunk in entries.chunks(MAX_ITEMS_PER_REQUEST) {
        commit_chunk(pass, chunk, state, report)?;
    }
    Ok(())
}

fn outgoing<'a>(items: &'a [Item], report: &mut PassReport) -> Vec<Outgoing<'a>> {
    let mut out = Vec::new();
    for item in items {
        let base_version = match item.action {
            Action::Upload { base_version } => base_version,
            Action::Conflict if item.copied => item.remote_version,
            Action::DeleteRemote { base_version } => {
                out.push(Outgoing {
                    path: &item.path,
                    base_version,
                    file: None,
                });
                continue;
            }
            _ => continue,
        };
        let Some(local) = &item.local else { continue };
        if local.stamp.size > MAX_OBJECT_BYTES {
            let why = format!(
                "{} is over the cloud's limit of {MAX_OBJECT_BYTES} bytes",
                item.path
            );
            report.fail(&item.path, Failure::Local(why));
            continue;
        }
        out.push(Outgoing {
            path: &item.path,
            base_version,
            file: Some((&local.sha256, local.stamp)),
        });
    }
    out
}

/// Announce and PUT the objects of `outgoing`; the hashes that failed.
fn upload_objects(
    pass: &Pass<'_>,
    outgoing: &[Outgoing<'_>],
    report: &mut PassReport,
) -> Result<BTreeSet<String>, CloudError> {
    let objects: BTreeSet<ObjectRef> = outgoing
        .iter()
        .filter_map(|out| out.file)
        .map(|(hash, stamp)| ObjectRef {
            sha256: hash.to_owned(),
            size: stamp.size,
        })
        .collect();
    let objects: Vec<ObjectRef> = objects.into_iter().collect();
    let mut failed = BTreeSet::new();
    for chunk in objects.chunks(MAX_ITEMS_PER_REQUEST) {
        let targets = match pass.cloud.upload_urls(chunk) {
            Ok(targets) => targets,
            Err(error) if error.ends_pass() => return Err(error),
            Err(error) => {
                for object in chunk {
                    fail_hash(
                        outgoing,
                        &object.sha256,
                        &Failure::Cloud(error.clone()),
                        report,
                    );
                    failed.insert(object.sha256.clone());
                }
                continue;
            }
        };
        for group in targets.chunks(PARALLEL_TRANSFERS) {
            put_group(pass, group, outgoing, &mut failed, report);
        }
    }
    Ok(failed)
}

/// PUT one group of objects, each read and hashed again first.
fn put_group(
    pass: &Pass<'_>,
    group: &[UploadTarget],
    outgoing: &[Outgoing<'_>],
    failed: &mut BTreeSet<String>,
    report: &mut PassReport,
) {
    let mut ready = Vec::new();
    for target in group {
        match read_object(pass, outgoing, &target.sha256) {
            Ok(bytes) => ready.push((target.clone(), bytes)),
            Err(why) => {
                fail_hash(outgoing, &target.sha256, &why, report);
                report.rerun = true;
                failed.insert(target.sha256.clone());
            }
        }
    }
    let results = pass.cloud.put_blobs(&ready);
    for ((target, _), result) in ready.iter().zip(results) {
        if let Err(error) = result {
            fail_hash(outgoing, &target.sha256, &Failure::Cloud(error), report);
            failed.insert(target.sha256.clone());
        }
    }
}

/// The bytes of a file going up as `hash`, if it still hashes so.
fn read_object(pass: &Pass<'_>, outgoing: &[Outgoing<'_>], hash: &str) -> Result<Vec<u8>, Failure> {
    let path = outgoing
        .iter()
        .find(|out| out.file.is_some_and(|(h, _)| h == hash))
        .map(|out| out.path)
        .ok_or_else(|| Failure::Local(format!("nothing to send as {hash}")))?;
    let file = pass.root.resolve(path).map_err(local_failure)?;
    let bytes = std::fs::read(&file).map_err(|e| Failure::Local(format!("reading {path}: {e}")))?;
    if sha256_hex(&bytes) == hash {
        Ok(bytes)
    } else {
        Err(Failure::Local(format!("{path} changed while it was sent")))
    }
}

fn fail_hash(outgoing: &[Outgoing<'_>], hash: &str, why: &Failure, report: &mut PassReport) {
    for out in outgoing {
        if out.file.is_some_and(|(h, _)| h == hash) {
            report.fail(out.path, why.clone());
        }
    }
}

/// Commit one batch and settle each path the cloud took.
fn commit_chunk(
    pass: &Pass<'_>,
    chunk: &[&Outgoing<'_>],
    state: &mut SyncState,
    report: &mut PassReport,
) -> Result<(), CloudError> {
    let entries: Vec<CommitEntry> = chunk
        .iter()
        .map(|out| CommitEntry {
            path: out.path.as_str().to_owned(),
            base_version: out.base_version,
            sha256: out.file.map(|(hash, _)| hash.to_owned()),
            deleted: out.file.is_none(),
        })
        .collect();
    let results = match pass
        .cloud
        .commit(&state.library, &entries, Some(pass.device))
    {
        Ok(results) => results,
        Err(error) if error.ends_pass() => return Err(error),
        Err(error) => {
            // Earlier entries may have landed; the next feed shows which.
            for out in chunk {
                report.fail(out.path, Failure::Cloud(error.clone()));
            }
            return Ok(());
        }
    };
    let by_path: HashMap<&str, &CommitResult> = results
        .iter()
        .map(|result| (result.path(), result))
        .collect();
    for out in chunk {
        settle(out, by_path.get(out.path.as_str()).copied(), state, report);
    }
    Ok(())
}

fn settle(
    out: &Outgoing<'_>,
    result: Option<&CommitResult>,
    state: &mut SyncState,
    report: &mut PassReport,
) {
    match result {
        Some(CommitResult::Ok { version, .. }) => {
            if out.file.is_some() {
                report.uploaded += 1;
            } else {
                report.deleted_remote += 1;
            }
            if *version == 0 {
                state.base.remove(out.path);
                return;
            }
            let base = Base {
                version: *version,
                sha256: out.file.map(|(hash, _)| hash.to_owned()),
                local: out.file.map(|(_, stamp)| stamp),
            };
            state.base.insert(out.path.clone(), base);
        }
        Some(CommitResult::Conflict { .. }) => {
            report.fail(
                out.path,
                Failure::Cloud(CloudError::Changed(out.path.clone())),
            );
        }
        Some(CommitResult::MissingObject { .. }) => {
            let missing = CloudError::MissingObject(out.path.to_string());
            report.fail(out.path, Failure::Cloud(missing));
        }
        None => {
            let lost = CloudError::Transfer(format!("no commit result for {}", out.path));
            report.fail(out.path, Failure::Cloud(lost));
        }
    }
}
