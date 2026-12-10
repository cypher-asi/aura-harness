//! What the stub holds, and aura-api's notes rules over it: libraries
//! per user, found or made by name, versions and tombstones per path, one
//! seq, each user's contents by hash, the quota and the limits.

use crate::sync::api::{MAX_ITEMS_PER_REQUEST, MAX_OBJECT_BYTES};
use crate::sync::naming::{library_name, sha256_hex};
use crate::sync::wire::{CommitEntry, CommitResult, FileEntry, Library};
use std::collections::{BTreeMap, BTreeSet};

/// A refusal: status, code and message, as `{"error":{"code","message"}}`
/// says it.
pub(super) type Refusal = (u16, &'static str, String);

fn invalid(message: impl Into<String>) -> Refusal {
    (400, "INVALID_REQUEST", message.into())
}

fn not_found(message: impl Into<String>) -> Refusal {
    (404, "NOT_FOUND", message.into())
}

/// One library and its rows.
pub(super) struct StubLibrary {
    pub(super) library: Library,
    pub(super) owner: String,
    pub(super) rows: BTreeMap<String, FileEntry>,
}

/// Everything the stub holds.
pub struct StubState {
    /// Bearer tokens the stub takes, as if zauth accepted them; each one
    /// is a user of its own
    pub tokens: BTreeSet<String>,
    /// The bytes each user may keep (512 MiB by default)
    pub quota: u64,
    /// The largest object taken (aura-api's 4 MiB by default)
    pub object_limit: u64,
    /// The largest page the stub sends, at most 1000
    pub page_max: u64,
    /// Calls made, as `METHOD what`
    pub calls: Vec<String>,
    /// Object PUTs answer 201 but keep nothing, as if lost
    pub drop_puts: bool,
    pub(super) libraries: BTreeMap<String, StubLibrary>,
    pub(super) seq: u64,
    /// Contents by owner, then hash
    pub(super) objects: BTreeMap<(String, String), Vec<u8>>,
    next_id: u64,
}

impl Default for StubState {
    fn default() -> Self {
        Self {
            tokens: BTreeSet::new(),
            quota: 512 * 1024 * 1024,
            object_limit: MAX_OBJECT_BYTES,
            page_max: 1000,
            calls: Vec::new(),
            drop_puts: false,
            libraries: BTreeMap::new(),
            seq: 0,
            objects: BTreeMap::new(),
            next_id: 0,
        }
    }
}

/// Whether `path` is a path aura-api takes.
pub(super) fn valid_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic();
    !path.is_empty()
        && path.chars().count() <= 1024
        && !path.chars().any(|c| c == '\\' || c.is_control())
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

fn size_of(bytes: &[u8]) -> u64 {
    u64::try_from(bytes.len()).unwrap_or(u64::MAX)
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
            _ => Err(not_found("no such library")),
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

    /// The library called `name`, and whether it was made now.
    pub(super) fn ensure(&mut self, owner: &str, name: &str) -> Result<(Library, bool), Refusal> {
        let name = library_name(name).ok_or_else(|| invalid("bad name"))?;
        if let Some(found) = self.list(owner).into_iter().find(|l| l.name == name) {
            return Ok((found, false));
        }
        self.next_id += 1;
        let library = Library {
            id: format!("00000000-0000-4000-8000-{:012x}", self.next_id),
            name,
            created_at_ms: 1_767_225_600_000,
        };
        let stub = StubLibrary {
            library: library.clone(),
            owner: owner.to_owned(),
            rows: BTreeMap::new(),
        };
        self.libraries.insert(library.id.clone(), stub);
        Ok((library, true))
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
        let limit = usize::try_from(limit.min(self.page_max.min(1000))).unwrap_or(1000);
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

    /// Which of `hashes` `owner` doesn't keep, in order, each once.
    pub(super) fn missing(&self, owner: &str, hashes: &[String]) -> Result<Vec<String>, Refusal> {
        if hashes.len() > MAX_ITEMS_PER_REQUEST {
            return Err(invalid("at most 200 hashes at once"));
        }
        if hashes.iter().any(|h| !valid_hash(h)) {
            return Err(invalid("bad hash"));
        }
        let mut seen = BTreeSet::new();
        Ok(hashes
            .iter()
            .filter(|h| seen.insert(h.as_str()))
            .filter(|h| !self.holds(owner, h))
            .cloned()
            .collect())
    }

    pub(super) fn holds(&self, owner: &str, hash: &str) -> bool {
        self.objects
            .contains_key(&(owner.to_owned(), hash.to_owned()))
    }

    fn bytes_used(&self, owner: &str) -> u64 {
        self.objects
            .iter()
            .filter(|((who, _), _)| who == owner)
            .map(|(_, bytes)| size_of(bytes))
            .sum()
    }

    /// Keep `bytes` as `owner`'s contents `hash`; whether they are new.
    pub(super) fn put_object(
        &mut self,
        owner: &str,
        hash: &str,
        bytes: Vec<u8>,
    ) -> Result<bool, Refusal> {
        if !valid_hash(hash) {
            return Err(invalid("bad hash"));
        }
        let size = size_of(&bytes);
        if size > self.object_limit {
            let limit = self.object_limit;
            return Err((413, "TOO_LARGE", format!("over {limit} bytes")));
        }
        if sha256_hex(&bytes) != hash {
            return Err((400, "HASH_MISMATCH", "the bytes hash otherwise".into()));
        }
        if self.holds(owner, hash) {
            return Ok(false);
        }
        if self.bytes_used(owner).saturating_add(size) > self.quota {
            return Err((413, "QUOTA_EXCEEDED", "over the quota".into()));
        }
        if !self.drop_puts {
            self.objects
                .insert((owner.to_owned(), hash.to_owned()), bytes);
        }
        Ok(true)
    }

    /// Commit `entries` to `id`: every entry checked first, so a bad one
    /// refuses the whole batch and nothing lands.
    pub(super) fn commit(
        &mut self,
        owner: &str,
        id: &str,
        entries: &[CommitEntry],
    ) -> Result<Vec<CommitResult>, Refusal> {
        self.library(owner, id)?;
        check_batch(entries)?;
        Ok(entries
            .iter()
            .map(|entry| self.commit_one(owner, id, entry))
            .collect())
    }

    fn commit_one(&mut self, owner: &str, id: &str, entry: &CommitEntry) -> CommitResult {
        let path = entry.path.clone();
        if let Some(hash) = &entry.sha256 {
            if !self.holds(owner, hash) {
                return CommitResult::MissingObject { path };
            }
        }
        let current = self
            .libraries
            .get(id)
            .and_then(|l| l.rows.get(&entry.path))
            .cloned();
        let fits = match &current {
            None => entry.base_version == 0,
            Some(row) => row.version == entry.base_version,
        };
        if !fits {
            return CommitResult::Conflict { path, current };
        }
        if current.is_none() && entry.sha256.is_none() {
            return CommitResult::Ok {
                path,
                version: 0,
                seq: 0,
            };
        }
        let seq = self.next_seq();
        let version = entry.base_version + 1;
        self.place_row(id, &path, entry.sha256.clone(), version, seq);
        CommitResult::Ok { path, version, seq }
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
        let Some(owner) = self.libraries.get(id).map(|l| l.owner.clone()) else {
            return;
        };
        let size = hash
            .as_ref()
            .and_then(|h| self.objects.get(&(owner, h.clone())))
            .map_or(0, |bytes| size_of(bytes));
        let row = FileEntry {
            path: path.to_owned(),
            deleted: hash.is_none(),
            sha256: hash,
            size,
            version,
            seq,
            updated_at_ms: 1_767_225_600_000,
        };
        if let Some(library) = self.libraries.get_mut(id) {
            library.rows.insert(path.to_owned(), row);
        }
    }
}

/// Every entry well formed, each path once, at most 200.
fn check_batch(entries: &[CommitEntry]) -> Result<(), Refusal> {
    if entries.len() > MAX_ITEMS_PER_REQUEST {
        return Err(invalid("at most 200 entries at once"));
    }
    let mut paths = BTreeSet::new();
    for entry in entries {
        if !valid_path(&entry.path) {
            return Err(invalid(format!("bad path {:?}", entry.path)));
        }
        if !paths.insert(entry.path.as_str()) {
            return Err(invalid("a path is named twice"));
        }
        let fine = match (&entry.sha256, entry.deleted) {
            (Some(hash), false) => valid_hash(hash),
            (None, true) => true,
            _ => false,
        };
        if !fine {
            return Err(invalid("each entry has a sha256 or is deleted, not both"));
        }
    }
    Ok(())
}
