//! Step 3, scan: walk the root and hash each file whose size or mtime
//! moved since its base; reuse the base's hash for the rest.
//!
//! The walk is textcat's: dot-files, temp files and the folders in
//! [`SKIPPED_FOLDERS`] are never walked, and a file over
//! [`MAX_OBJECT_BYTES`] is never read.

use crate::roots::Root;
use crate::sync::api::{MAX_OBJECT_BYTES, SKIPPED_FOLDERS};
use crate::sync::naming::sha256_hex;
use crate::sync::{Base, Stamp};
use crate::tree::list;
use aura_core_notes::NotePath;
use std::collections::BTreeMap;

/// A file of this device.
#[derive(Debug, Clone)]
pub(super) struct LocalFile {
    pub(super) sha256: String,
    pub(super) stamp: Stamp,
}

/// What the scan found.
pub(super) struct Scan {
    pub(super) files: BTreeMap<NotePath, LocalFile>,
    /// Files and folders that couldn't be read: left alone this pass, so
    /// they never read as deleted
    unreadable: Vec<NotePath>,
    /// Files over [`MAX_OBJECT_BYTES`], never read: left alone
    pub(super) too_large: Vec<NotePath>,
}

impl Scan {
    /// Whether `path` is, or is in, something that couldn't be read.
    pub(super) fn skips(&self, path: &NotePath) -> bool {
        self.unreadable.iter().any(|bad| path.starts_with(bad))
    }

    /// Whether `path` is a file too large for the cloud.
    pub(super) fn is_too_large(&self, path: &NotePath) -> bool {
        self.too_large.contains(path)
    }
}

/// What reading one file gave.
enum Read {
    File(LocalFile),
    TooLarge,
    Unreadable,
}

/// Scan `root`; `None` when its folder can't be listed at all.
pub(super) fn scan(root: &Root, base: &BTreeMap<NotePath, Base>) -> Option<Scan> {
    let mut scan = Scan {
        files: BTreeMap::new(),
        unreadable: Vec::new(),
        too_large: Vec::new(),
    };
    let mut folders: Vec<Option<NotePath>> = vec![None];
    while let Some(folder) = folders.pop() {
        let entries = match (list(root, folder.as_ref()), folder) {
            (Ok(entries), _) => entries,
            (Err(_), None) => return None,
            (Err(_), Some(folder)) => {
                scan.unreadable.push(folder);
                continue;
            }
        };
        for entry in entries {
            if entry.folder {
                if !SKIPPED_FOLDERS.contains(&entry.path.file_name()) {
                    folders.push(Some(entry.path));
                }
                continue;
            }
            match local_file(root, &entry.path, base.get(&entry.path)) {
                Read::File(file) => {
                    scan.files.insert(entry.path, file);
                }
                Read::TooLarge => scan.too_large.push(entry.path),
                Read::Unreadable => scan.unreadable.push(entry.path),
            }
        }
    }
    Some(scan)
}

fn local_file(root: &Root, path: &NotePath, base: Option<&Base>) -> Read {
    let Some((file, stamp)) = root
        .resolve(path)
        .ok()
        .and_then(|file| Stamp::of(&file).map(|stamp| (file, stamp)))
    else {
        return Read::Unreadable;
    };
    if stamp.size > MAX_OBJECT_BYTES {
        return Read::TooLarge;
    }
    if let Some(Base {
        sha256: Some(sha256),
        local: Some(seen),
        ..
    }) = base
    {
        if *seen == stamp {
            return Read::File(LocalFile {
                sha256: sha256.clone(),
                stamp,
            });
        }
    }
    match std::fs::read(&file) {
        Ok(bytes) => Read::File(LocalFile {
            sha256: sha256_hex(&bytes),
            stamp,
        }),
        Err(_) => Read::Unreadable,
    }
}
