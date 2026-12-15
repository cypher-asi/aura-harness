//! The cache's folder on the runner's disk: blocking reads and writes
//! of its index, key and packed builds. One process writes it (the
//! runner's node); a lock serializes its index changes there.
//!
//! ## Invariants
//!
//! - A packed build is written through a temporary file and a rename,
//!   and is in the index only once its file is whole.
//! - The index is written the same way, so a reader never sees half of
//!   one; one that doesn't parse reads as empty.
//! - Every record kept is attested with the cache's attestation key
//!   ([`super::attest`]); builds never run as this folder's owner
//!   (`jail.rs`), so none can write the index, the packed builds or the
//!   keys.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use parking_lot::Mutex;

use super::{
    packed_file, parse_key, prune, sha256_hex, BuildOrigin, BuildRecord, CacheIndex, INDEX_FILE,
    INDEX_VERSION, KEY_FILE, MAX_BUILDS, MAX_PACKED_BYTES,
};

/// A published build's facts, as [`CacheStore::publish`] is given them.
#[derive(Debug, Clone, Copy)]
pub struct Published<'a> {
    /// The commit it was built from
    pub commit: &'a str,
    /// The folder, relative to the repo's top, it was built in
    pub dir: &'a str,
    /// The built binary
    pub binary: &'a Path,
    /// Now, in ms since the epoch
    pub now_ms: u64,
}

/// How a build kept with [`CacheStore::publish_as`] was made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Provenance {
    /// Published from a tip, or built on request
    pub origin: BuildOrigin,
    /// The blake3 of the source delta on top of its commit
    pub delta: Option<String>,
    /// Its toolchain's fingerprint
    pub toolchain: Option<String>,
}

/// The cache's folder.
#[derive(Debug)]
pub struct CacheStore {
    dir: PathBuf,
    key: [u8; 32],
    /// The key records are attested with ([`super::attest`])
    attest_key: [u8; 32],
    /// Held across each read-change-write of the index
    index_lock: Mutex<()>,
    /// Held while a pushed build is checked and taken in, so two
    /// requests for it check it once
    pub(super) intake_lock: Mutex<()>,
}

impl CacheStore {
    /// The cache in `dir`, made with a new key when it has none.
    ///
    /// # Errors
    /// The folder or its key can't be made or read.
    pub fn open(dir: &Path) -> std::io::Result<Self> {
        std::fs::create_dir_all(dir.join(super::intake::INCOMING_FOLDER))?;
        std::fs::create_dir_all(dir.join(super::request::REQUESTS_FOLDER))?;
        let key = read_or_make_key(&dir.join(KEY_FILE))?;
        let attest_key = read_or_make_key(&dir.join(super::attest::ATTEST_KEY_FILE))?;
        Ok(Self {
            dir: dir.to_path_buf(),
            key,
            attest_key,
            index_lock: Mutex::new(()),
            intake_lock: Mutex::new(()),
        })
    }

    /// Its folder.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Its key, which [`super::capability`] derives each build's bearer
    /// from.
    #[must_use]
    pub const fn key(&self) -> &[u8; 32] {
        &self.key
    }

    /// The key its records are attested with.
    #[must_use]
    pub const fn attest_key(&self) -> &[u8; 32] {
        &self.attest_key
    }

    /// What it holds now that its node attested: what counts as built.
    #[must_use]
    pub fn attested(&self) -> CacheIndex {
        self.index().attested(&self.attest_key)
    }

    /// Where build `build` is kept packed.
    #[must_use]
    pub fn packed_path(&self, build: &str) -> PathBuf {
        self.dir.join(packed_file(build))
    }

    /// What it holds now.
    #[must_use]
    pub fn index(&self) -> CacheIndex {
        match std::fs::read(self.dir.join(INDEX_FILE)) {
            Ok(bytes) => CacheIndex::parse(&bytes),
            Err(_) => CacheIndex::default(),
        }
    }

    /// Build `build`'s record, when it holds it.
    #[must_use]
    pub fn get(&self, build: &str) -> Option<BuildRecord> {
        self.index().get(build).cloned()
    }

    /// Mark build `build` used at `now_ms`, so pruning keeps it.
    ///
    /// # Errors
    /// The index can't be written.
    pub fn touch(&self, build: &str, now_ms: u64) -> std::io::Result<()> {
        self.change(|index| {
            if let Some(record) = index.builds.iter_mut().find(|r| r.build == build) {
                record.used_ms = record.used_ms.max(now_ms);
            }
        })
    }

    /// Say the publisher builds `commit` now, or nothing.
    ///
    /// # Errors
    /// The index can't be written.
    pub fn set_building(&self, commit: Option<&str>) -> std::io::Result<()> {
        self.change(|index| index.building = commit.map(str::to_string))
    }

    /// Pack and keep the binary `published` names, then prune the cache;
    /// the build's record.
    ///
    /// # Errors
    /// The binary can't be read, or the cache can't be written.
    pub fn publish(&self, published: Published<'_>) -> std::io::Result<BuildRecord> {
        self.publish_as(published, Provenance::default())
    }

    /// [`Self::publish`], recording how the build was made.
    ///
    /// # Errors
    /// As [`Self::publish`].
    pub fn publish_as(
        &self,
        published: Published<'_>,
        provenance: Provenance,
    ) -> std::io::Result<BuildRecord> {
        let bytes = std::fs::read(published.binary)?;
        let build = crate::fleet::build_digest(&bytes);
        let packed = pack(&bytes)?;
        write_replacing(&self.packed_path(&build), &packed)?;
        let record = BuildRecord {
            build: build.clone(),
            commit: published.commit.to_string(),
            sha256: sha256_hex(&bytes),
            size: bytes.len() as u64,
            packed_size: packed.len() as u64,
            published_ms: published.now_ms,
            used_ms: published.now_ms,
            dir: published.dir.to_string(),
            origin: provenance.origin,
            delta: provenance.delta,
            toolchain: provenance.toolchain,
            attestation: None,
        };
        self.keep(record)
    }

    /// Attest and index `record`, whose packed file is whole, replacing
    /// any record of the same build, then prune the cache; the record as
    /// kept.
    ///
    /// # Errors
    /// The index can't be written.
    pub(super) fn keep(&self, mut record: BuildRecord) -> std::io::Result<BuildRecord> {
        record.attestation = Some(super::attest::attest(&self.attest_key, &record));
        let mut removed = Vec::new();
        self.change(|index| {
            index.builds.retain(|r| r.build != record.build);
            index.builds.push(record.clone());
            removed = prune(index, MAX_BUILDS, MAX_PACKED_BYTES);
        })?;
        for gone in removed {
            // A file left behind only takes space; the index no longer
            // names it.
            let _ = std::fs::remove_file(self.packed_path(&gone));
        }
        Ok(record)
    }

    /// Read the index, apply `edit`, write it back, under the lock.
    fn change(&self, edit: impl FnOnce(&mut CacheIndex)) -> std::io::Result<()> {
        let _held = self.index_lock.lock();
        let mut index = self.index();
        edit(&mut index);
        index.version = INDEX_VERSION;
        let bytes = serde_json::to_vec_pretty(&index).map_err(std::io::Error::other)?;
        write_replacing(&self.dir.join(INDEX_FILE), &bytes)
    }
}

/// `binary` gzipped, as uploads are packed: machines unpack it with
/// `gzip -d`.
pub fn pack(binary: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut encoder = flate2::write::GzEncoder::new(
        Vec::with_capacity(binary.len() / 2),
        flate2::Compression::fast(),
    );
    encoder.write_all(binary)?;
    encoder.finish()
}

/// `packed` unpacked, at most `max` bytes.
pub(crate) fn unpack(packed: &[u8], max: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read as _;
    let mut binary = Vec::new();
    flate2::read::GzDecoder::new(packed)
        .take(max.saturating_add(1))
        .read_to_end(&mut binary)?;
    if binary.len() as u64 > max {
        return Err(std::io::Error::other(format!(
            "unpacks to more than {max} bytes"
        )));
    }
    Ok(binary)
}

/// Write `bytes` at `path` through a temporary file and a rename.
pub(crate) fn write_replacing(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_os_string();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// The key at `path`, made (mode 0600) when there is none or it doesn't
/// read as one.
fn read_or_make_key(path: &Path) -> std::io::Result<[u8; 32]> {
    if let Some(key) = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| parse_key(&text))
    {
        return Ok(key);
    }
    let mut key = [0u8; 32];
    key[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    key[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options.open(path)?.write_all(hex::encode(key).as_bytes())?;
    Ok(key)
}
