//! What the stub cloud holds, and the contract's rules over it: one
//! global seq, versions and tombstones per path, announced and stored
//! objects, the quota and the limits.

use crate::sync::api::{MAX_ITEMS_PER_REQUEST, MAX_OBJECT_BYTES};
use crate::sync::naming::{library_name, sha256_hex};
use crate::sync::wire::{CommitEntry, CommitResult, FileEntry, Library, ObjectRef};
use std::collections::{BTreeMap, BTreeSet};

/// A refusal: status, code and message, as `{code, message}` says it.
pub(super) type Refusal = (u16, &'static str, String);

fn invalid(message: impl Into<String>) -> Refusal {
    (400, "invalid", message.into())
}

/// One library and its rows.
pub(super) struct StubLibrary {
    pub(super) library: Library,
    pub(super) owner: String,
    pub(super) rows: BTreeMap<String, FileEntry>,
}

/// Everything the stub cloud holds.
pub struct StubState {
    /// Tokens the stub takes, as if zOS accepted them
    pub tokens: BTreeSet<String>,
    /// The quota per user in bytes (512 MiB by default)
    pub quota: u64,
    /// The largest page the stub sends, at most 1000
    pub page_max: u64,
    /// The device ids that came with calls (`None`: none, or invalid)
    pub devices: Vec<Option<String>>,
    /// The device names commits named
    pub device_names: Vec<String>,
    /// Calls made, as `METHOD path`
    pub calls: Vec<String>,
    /// Blob PUTs answer 200 but store nothing, as if lost
    pub drop_puts: bool,
    pub(super) libraries: BTreeMap<String, StubLibrary>,
    pub(super) seq: u64,
    pub(super) announced: BTreeMap<String, u64>,
    pub(super) blobs: BTreeMap<String, Vec<u8>>,
    pub(super) confirmed: BTreeSet<String>,
    next_id: u64,
}

impl Default for StubState {
    fn default() -> Self {
        Self {
            tokens: BTreeSet::new(),
            quota: 512 * 1024 * 1024,
            page_max: 1000,
            devices: Vec::new(),
            device_names: Vec::new(),
            calls: Vec::new(),
            drop_puts: false,
            libraries: BTreeMap::new(),
            seq: 0,
            announced: BTreeMap::new(),
            blobs: BTreeMap::new(),
            confirmed: BTreeSet::new(),
            next_id: 0,
        }
    }
}

/// Whether `path` is a path textcat's cloud takes.
pub(super) fn valid_path(path: &str) -> bool {
    let drive =
        path.len() >= 2 && path.as_bytes()[1] == b':' && path.as_bytes()[0].is_ascii_alphabetic();
    !path.is_empty()
        && path.chars().count() <= 1024
        && !path
            .chars()
            .any(|c| c == '\\' || ('\0'..='\u{1f}').contains(&c) || c == '\u{7f}')
        && !path.starts_with('/')
        && !drive
        && path
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

pub(super) fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl StubState {
    /// The next seq.
    pub(super) const fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    pub(super) fn library(&mut self, owner: &str, id: &str) -> Result<&mut StubLibrary, Refusal> {
        match self.libraries.get_mut(id) {
            Some(library) if library.owner == owner => Ok(library),
            _ => Err((404, "not_found", format!("no library {id}"))),
        }
    }

    pub(super) fn list(&self, owner: &str) -> Vec<Library> {
        let mut libraries: Vec<Library> = self
            .libraries
            .values()
            .filter(|l| l.owner == owner)
            .map(|l| l.library.clone())
            .collect();
        libraries.sort_by(|a, b| a.name.cmp(&b.name));
        libraries
    }

    pub(super) fn create(&mut self, owner: &str, name: &str) -> Result<Library, Refusal> {
        let name = library_name(name).ok_or_else(|| invalid("bad name"))?;
        let taken: BTreeSet<String> = self.list(owner).into_iter().map(|l| l.name).collect();
        let free = (1..=50)
            .map(|n| {
                if n == 1 {
                    name.clone()
                } else {
                    format!("{name} ({n})")
                }
            })
            .find(|candidate| !taken.contains(candidate))
            .ok_or((409, "name_taken", format!("{name} is taken")))?;
        self.next_id += 1;
        let library = Library {
            id: format!("00000000-0000-4000-8000-{:012x}", self.next_id),
            name: free,
            created_at: "2026-01-01T00:00:00.000Z".into(),
        };
        let owner = owner.to_owned();
        let rows = BTreeMap::new();
        self.libraries.insert(
            library.id.clone(),
            StubLibrary {
                library: library.clone(),
                owner,
                rows,
            },
        );
        Ok(library)
    }

    /// The entries of `id` after `since`, at most `limit`, and whether
    /// more follow.
    pub(super) fn changes(
        &mut self,
        owner: &str,
        id: &str,
        since: u64,
        limit: u64,
    ) -> Result<(Vec<FileEntry>, bool), Refusal> {
        let limit = usize::try_from(limit.clamp(1, self.page_max.min(1000))).unwrap_or(1000);
        let library = self.library(owner, id)?;
        let mut entries: Vec<FileEntry> = library
            .rows
            .values()
            .filter(|row| row.seq > since)
            .cloned()
            .collect();
        entries.sort_by_key(|row| row.seq);
        let more = entries.len() > limit;
        entries.truncate(limit);
        Ok((entries, more))
    }

    /// Which of `objects` to PUT; announces them.
    pub(super) fn upload_urls(&mut self, objects: &[ObjectRef]) -> Result<Vec<ObjectRef>, Refusal> {
        if objects.len() > MAX_ITEMS_PER_REQUEST {
            return Err(invalid("too many objects"));
        }
        if objects.iter().any(|o| !valid_hash(&o.sha256)) {
            return Err(invalid("bad hash"));
        }
        if objects.iter().any(|o| o.size > MAX_OBJECT_BYTES) {
            return Err((413, "too_large", "an object is too large".into()));
        }
        let fresh: Vec<ObjectRef> = objects
            .iter()
            .filter(|o| !self.confirmed.contains(&o.sha256))
            .cloned()
            .collect();
        let used: u64 = self
            .confirmed
            .iter()
            .filter_map(|h| self.announced.get(h))
            .sum();
        let adding: u64 = fresh.iter().map(|o| o.size).sum();
        if used + adding > self.quota {
            return Err((413, "quota_exceeded", "over the quota".into()));
        }
        for object in &fresh {
            self.announced.insert(object.sha256.clone(), object.size);
        }
        Ok(fresh)
    }

    /// Store a PUT body for `hash`, which must have been announced at
    /// exactly its size.
    pub(super) fn put_blob(&mut self, hash: &str, bytes: Vec<u8>) -> Result<(), Refusal> {
        let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if self.announced.get(hash) != Some(&size) {
            return Err(invalid("not announced at that size"));
        }
        if self.drop_puts {
            return Ok(());
        }
        self.blobs.insert(hash.to_owned(), bytes);
        Ok(())
    }

    /// Whether every one of `hashes` is confirmed.
    pub(super) fn all_confirmed(&self, hashes: &[String]) -> Result<(), Refusal> {
        if hashes.len() > MAX_ITEMS_PER_REQUEST || hashes.iter().any(|h| !valid_hash(h)) {
            return Err(invalid("bad hashes"));
        }
        match hashes.iter().find(|h| !self.confirmed.contains(*h)) {
            Some(hash) => Err((404, "not_found", format!("unknown object {hash}"))),
            None => Ok(()),
        }
    }

    /// Commit `entries` to `id`, one at a time: a bad entry stops the
    /// batch with earlier ones committed.
    pub(super) fn commit(
        &mut self,
        owner: &str,
        id: &str,
        entries: &[CommitEntry],
    ) -> Result<Vec<CommitResult>, Refusal> {
        self.library(owner, id)?;
        if entries.len() > MAX_ITEMS_PER_REQUEST {
            return Err(invalid("too many entries"));
        }
        let mut results = Vec::new();
        for entry in entries {
            results.push(self.commit_one(id, entry)?);
        }
        Ok(results)
    }

    fn commit_one(&mut self, id: &str, entry: &CommitEntry) -> Result<CommitResult, Refusal> {
        if !valid_path(&entry.path) {
            return Err(invalid(format!("bad path {:?}", entry.path)));
        }
        let hash = match (&entry.sha256, entry.deleted) {
            (Some(hash), false) if valid_hash(hash) => Some(hash.clone()),
            (_, true) => None,
            _ => return Err(invalid("bad or missing sha256")),
        };
        if let Some(hash) = &hash {
            if !self.object_stored(hash) {
                return Ok(CommitResult::MissingObject {
                    path: entry.path.clone(),
                });
            }
        }
        let current = self
            .libraries
            .get(id)
            .and_then(|l| l.rows.get(&entry.path))
            .cloned();
        let fits = match (&current, entry.base_version) {
            (None, 0) => true,
            (Some(row), base) => base > 0 && row.version == base,
            (None, _) => false,
        };
        if !fits {
            return Ok(CommitResult::Conflict {
                path: entry.path.clone(),
                current,
            });
        }
        if current.is_none() && hash.is_none() {
            let path = entry.path.clone();
            return Ok(CommitResult::Ok {
                path,
                version: 0,
                seq: 0,
            });
        }
        Ok(self.write_row(id, &entry.path, hash, entry.base_version + 1))
    }

    fn object_stored(&mut self, hash: &str) -> bool {
        if self.confirmed.contains(hash) {
            return true;
        }
        let stored = match (self.announced.get(hash), self.blobs.get(hash)) {
            (Some(size), Some(bytes)) => {
                u64::try_from(bytes.len()).ok() == Some(*size) && sha256_hex(bytes) == hash
            }
            _ => false,
        };
        if stored {
            self.confirmed.insert(hash.to_owned());
        }
        stored
    }

    /// Write `path`'s row at `version` with a new seq.
    pub(super) fn write_row(
        &mut self,
        id: &str,
        path: &str,
        hash: Option<String>,
        version: u32,
    ) -> CommitResult {
        let seq = self.next_seq();
        self.place_row(id, path, hash, version, seq);
        CommitResult::Ok {
            path: path.to_owned(),
            version,
            seq,
        }
    }

    /// Put `path`'s row at `version` and `seq`, whatever seq says.
    pub(super) fn place_row(
        &mut self,
        id: &str,
        path: &str,
        hash: Option<String>,
        version: u32,
        seq: u64,
    ) {
        let size = hash
            .as_ref()
            .and_then(|h| self.blobs.get(h))
            .map_or(0, |b| u64::try_from(b.len()).unwrap_or(u64::MAX));
        let row = FileEntry {
            path: path.to_owned(),
            deleted: hash.is_none(),
            sha256: hash,
            size,
            version,
            seq,
            updated_at: "2026-01-01T00:00:00.000Z".into(),
        };
        if let Some(library) = self.libraries.get_mut(id) {
            library.rows.insert(path.to_owned(), row);
        }
    }
}
