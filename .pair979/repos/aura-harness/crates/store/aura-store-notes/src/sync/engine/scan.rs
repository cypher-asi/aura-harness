//! Step 3, scan: walk the root and hash each file whose size or mtime
//! moved since its base; reuse the base's hash for the rest.

use crate::roots::Root;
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
}

impl Scan {
    /// Whether `path` is, or is in, something that couldn't be read.
    pub(super) fn skips(&self, path: &NotePath) -> bool {
        self.unreadable.iter().any(|bad| path.starts_with(bad))
    }
}

/// Scan `root`; `None` when its folder can't be listed at all.
pub(super) fn scan(root: &Root, base: &BTreeMap<NotePath, Base>) -> Option<Scan> {
    let mut scan = Scan {
        files: BTreeMap::new(),
        unreadable: Vec::new(),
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
                folders.push(Some(entry.path));
            } else {
                match local_file(root, &entry.path, base.get(&entry.path)) {
                    Some(file) => {
                        scan.files.insert(entry.path, file);
                    }
                    None => scan.unreadable.push(entry.path),
                }
            }
        }
    }
    Some(scan)
}

fn local_file(root: &Root, path: &NotePath, base: Option<&Base>) -> Option<LocalFile> {
    let file = root.resolve(path).ok()?;
    let stamp = Stamp::of(&file)?;
    if let Some(Base {
        sha256: Some(sha256),
        local: Some(seen),
        ..
    }) = base
    {
        if *seen == stamp {
            return Some(LocalFile {
                sha256: sha256.clone(),
                stamp,
            });
        }
    }
    let bytes = std::fs::read(&file).ok()?;
    Some(LocalFile {
        sha256: sha256_hex(&bytes),
        stamp,
    })
}
