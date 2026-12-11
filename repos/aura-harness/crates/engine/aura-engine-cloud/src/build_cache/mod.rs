//! The cloud build cache: aura builds the merge queue runner publishes
//! after each landing, which the hub adopts and new machines download
//! from the runner instead of from the user's computer.
//!
//! A machine may only run the build the hub's cloud build is (its build
//! id, the first 16 hex of its blake3 hash), and a build made on the
//! runner is never byte-identical to one made on the user's computer. So
//! the hub **adopts** a published build ([`crate::snapshots`],
//! `adopt.rs`): when its source tree is clean at a commit the runner
//! built, it downloads that build as its cloud build instead of
//! compiling one. Its build id is then the cached build's by
//! construction, and machines fetch it from the runner in a second or
//! two (`fleet/build_fetch.rs`). Anything else (a dirty tree, a branch,
//! a commit not built yet, a runner asleep, off or unreachable, a hash
//! that doesn't match) is a miss, and the machine gets today's upload.
//!
//! ## Where it lives
//!
//! On the runner machine's persistent disk, [`cache_dir`]: next to the
//! runner's clone and work folder, served by its node. No other cloud
//! resource or credential exists for it. The folder holds:
//!
//! - `<build>.gz`: the build, gzipped as uploads are ([`packed_file`]);
//! - [`INDEX_FILE`]: a [`CacheIndex`], one [`BuildRecord`] per build and
//!   the commit being built;
//! - [`KEY_FILE`]: 32 random bytes in hex, mode 0600, made on first use;
//! - [`attest::ATTEST_KEY_FILE`]: the key every record is attested with;
//! - `staging/` and `build.log`.
//!
//! Builds themselves run elsewhere, in the jail ([`jail`]): as their own
//! user, without network, sudo, the node's environment or its home, so
//! none can write this folder or read its keys.
//!
//! ## Keying
//!
//! By build id, the same digest the hub and nodes already compare
//! (`fleet::build_digest`), and indexed by commit and build folder for
//! adoption ([`CacheIndex::by_commit`]).
//!
//! ## Authentication
//!
//! - Publishing happens only on the runner and only writes its own disk
//!   (`publish.rs`): no publishing credential exists, so none can reach
//!   a member machine.
//! - The hub reads the cache with its boxd key, through boxd's file
//!   calls on the runner machine.
//! - A member machine reads one build with its [`capability`]: the
//!   cache key's keyed blake3 hash of the build id. It opens only
//!   `GET /v1/builds/<build>/packed` for that build, which the machine
//!   is about to install anyway. It reaches the machine on the fetch
//!   command's stdin, as a curl header, and is never written to its disk
//!   ([`fetch`]).
//! - Attestation: the hub adopts only a record the node attested with
//!   the attestation key ([`attest`]), so an index entry a build could
//!   have written is never taken.
//! - Integrity: the hub checks an adopted build's blake3 digest and
//!   sha256 before installing it; a machine checks the build it fetched
//!   against the sha256 the hub computed from its own bytes, not the
//!   cache's, before it is run.
//!
//! ## Pushed builds
//!
//! With `AURA_BUILD_SOURCE=cloud` (the default), a hub whose build the
//! cache lacks pushes it **once** instead of uploading it to each machine
//! (`fleet/build_push.rs`): it uploads the packed build and a small
//! manifest into [`intake::INCOMING_FOLDER`], and the runner's node takes
//! it in on the first request for it ([`CacheStore::take_pushed`]),
//! after checking that its blake3 digest is its id and its sha256 the
//! manifest's. The node stays the cache's only writer. A pushed build is
//! indexed with [`BuildOrigin::Pushed`] and no commit, so adoption never
//! takes it for a commit.
//!
//! ## Pruning
//!
//! After each publish the least recently used builds beyond
//! [`MAX_BUILDS`], or beyond [`MAX_PACKED_BYTES`] packed, are deleted
//! ([`prune`]); the newest is never pruned. Serving a build marks it
//! used, so a build machines still fetch stays. A pruned build is a miss.

use std::path::PathBuf;

use aura_exec_merge_queue::runner::RunnerSpec;
use serde::{Deserialize, Serialize};
use sha2::Digest as _;

pub mod attest;
pub mod delta_apply;
pub mod fetch;
pub mod intake;
pub mod jail;
pub mod key;
pub mod provider;
pub mod publish;
pub mod request;
pub mod store;
pub mod toolchain;

pub use store::CacheStore;

/// Most builds the cache keeps.
pub const MAX_BUILDS: usize = 40;
/// Most packed bytes the cache keeps.
pub const MAX_PACKED_BYTES: u64 = 3 * 1024 * 1024 * 1024;
/// The cache's folder, next to the runner's `repo` and `work`.
pub const CACHE_FOLDER: &str = "builds";
/// The index file in the cache's folder.
pub const INDEX_FILE: &str = "index.json";
/// The key file in the cache's folder.
pub const KEY_FILE: &str = "key";
/// Most bytes of a packed build the hub downloads.
pub const MAX_PACKED_DOWNLOAD: u64 = 256 * 1024 * 1024;
/// Most bytes of an index the hub reads.
pub const MAX_INDEX_BYTES: u64 = 1024 * 1024;

/// One published build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildRecord {
    /// Its build id: the first 16 hex of its blake3 hash
    pub build: String,
    /// The full commit it was built from
    pub commit: String,
    /// The sha256 of the unpacked binary, in hex
    pub sha256: String,
    /// The unpacked binary's size
    pub size: u64,
    /// The packed file's size
    pub packed_size: u64,
    /// When it was published, in ms since the epoch
    pub published_ms: u64,
    /// When it was last published or served, in ms since the epoch
    pub used_ms: u64,
    /// The folder, relative to the repo's top, it was built in
    /// (`cloud_build` in the queue's config)
    pub dir: String,
    /// How it came into the cache; an index from before pushes reads as
    /// published
    #[serde(default)]
    pub origin: BuildOrigin,
    /// The blake3 of the source delta applied on top of `commit`, for a
    /// build of a dirty tree ([`key::BuildKey`]); `None` for a commit
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
    /// The toolchain it was built with: the first 16 hex of the blake3 of
    /// the commit's `rust-toolchain.toml`, when it has one
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolchain: Option<String>,
    /// The node's attestation of this record ([`attest::attest`]): only
    /// an attested record is adopted or counted as built
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attestation: Option<String>,
}

/// How a build came into the cache.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BuildOrigin {
    /// The runner built it from the target's tip (`publish.rs`)
    #[default]
    Published,
    /// A hub pushed its own build once, for its machines to fetch
    /// (`intake.rs`); it has no commit or folder
    Pushed,
    /// The build provider built it on a hub's request (`request.rs`): a
    /// commit, or a commit with a source delta on top
    Requested,
}

/// The version of the index this code writes: 2 added
/// [`BuildRecord::origin`] and this field. Version 1, which has neither,
/// still reads (as published builds).
pub const INDEX_VERSION: u32 = 2;

/// What the cache holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheIndex {
    /// The index's version; 1 when it doesn't say
    #[serde(default = "first_version")]
    pub version: u32,
    /// Its builds, in no order
    #[serde(default)]
    pub builds: Vec<BuildRecord>,
    /// The commit the publisher builds right now
    #[serde(default)]
    pub building: Option<String>,
}

impl Default for CacheIndex {
    fn default() -> Self {
        Self {
            version: INDEX_VERSION,
            builds: Vec::new(),
            building: None,
        }
    }
}

/// The version of an index that doesn't name one.
const fn first_version() -> u32 {
    1
}

impl CacheIndex {
    /// The index in `bytes`; an empty one when they don't parse, so a
    /// corrupt index is a miss, never an error.
    #[must_use]
    pub fn parse(bytes: &[u8]) -> Self {
        serde_json::from_slice(bytes).unwrap_or_else(|err| {
            tracing::warn!(error = %err, "the cloud build cache's index doesn't parse; read as empty");
            Self::default()
        })
    }

    /// The build with id `build`.
    #[must_use]
    pub fn get(&self, build: &str) -> Option<&BuildRecord> {
        self.builds.iter().find(|record| record.build == build)
    }

    /// The build of `commit` made in folder `dir`, with no delta on top.
    #[must_use]
    pub fn by_commit(&self, commit: &str, dir: &str) -> Option<&BuildRecord> {
        self.by_key(commit, None, dir)
    }

    /// The build of `commit` with the source delta whose blake3 is
    /// `delta` (none: the commit alone) on top, made in folder `dir`.
    #[must_use]
    pub fn by_key(&self, commit: &str, delta: Option<&str>, dir: &str) -> Option<&BuildRecord> {
        self.builds
            .iter()
            .filter(|record| {
                record.origin != BuildOrigin::Pushed
                    && record.commit == commit
                    && record.delta.as_deref() == delta
                    && same_dir(&record.dir, dir)
            })
            .max_by_key(|record| record.published_ms)
    }

    /// Whether the publisher builds `commit` right now.
    #[must_use]
    pub fn is_building(&self, commit: &str) -> bool {
        self.building.as_deref() == Some(commit)
    }
}

/// Whether two folders relative to a repo's top are the same one.
fn same_dir(a: &str, b: &str) -> bool {
    let clean = |dir: &str| {
        let dir = dir.trim_matches('/').trim_start_matches("./");
        if dir == "." { "" } else { dir }.to_string()
    };
    clean(a) == clean(b)
}

/// Remove from `index` the least recently used builds beyond `max_builds`
/// or `max_bytes` packed, never the newest published one; returns the
/// ids removed, whose files the caller deletes.
pub fn prune(index: &mut CacheIndex, max_builds: usize, max_bytes: u64) -> Vec<String> {
    let newest = index
        .builds
        .iter()
        .max_by_key(|record| record.published_ms)
        .map(|record| record.build.clone());
    index
        .builds
        .sort_by_key(|record| std::cmp::Reverse(record.used_ms));
    let mut kept = Vec::with_capacity(index.builds.len());
    let mut removed = Vec::new();
    let mut bytes = 0u64;
    // The newest is counted first, so it always fits.
    let (first, rest): (Vec<_>, Vec<_>) = index
        .builds
        .drain(..)
        .partition(|record| Some(&record.build) == newest.as_ref());
    for record in first.into_iter().chain(rest) {
        let fits = kept.is_empty()
            || (kept.len() < max_builds && bytes.saturating_add(record.packed_size) <= max_bytes);
        if fits {
            bytes = bytes.saturating_add(record.packed_size);
            kept.push(record);
        } else {
            removed.push(record.build);
        }
    }
    index.builds = kept;
    removed
}

/// The cache folder of the runner `spec` runs: next to its clone.
#[must_use]
pub fn cache_dir(spec: &RunnerSpec) -> PathBuf {
    spec.repo.parent().map_or_else(
        || spec.work.join(CACHE_FOLDER),
        |top| top.join(CACHE_FOLDER),
    )
}

/// The file a build is kept packed in, in the cache's folder.
#[must_use]
pub fn packed_file(build: &str) -> String {
    format!("{build}.gz")
}

/// Whether `id` is a build id: 16 lowercase hex characters.
#[must_use]
pub fn is_build_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `hex` is a sha256 in lowercase hex.
#[must_use]
pub fn is_sha256(hex: &str) -> bool {
    hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The bearer that opens build `build` alone: the cache key's keyed
/// blake3 hash of the build id, in hex.
#[must_use]
pub fn capability(key: &[u8; 32], build: &str) -> String {
    blake3::keyed_hash(key, build.as_bytes())
        .to_hex()
        .to_string()
}

/// Whether `bearer` is [`capability`] of `build` under `key`, compared in
/// constant time.
#[must_use]
pub fn opens(key: &[u8; 32], build: &str, bearer: &str) -> bool {
    let Ok(given) = blake3::Hash::from_hex(bearer.trim()) else {
        return false;
    };
    // `blake3::Hash`'s equality is constant-time.
    given == blake3::keyed_hash(key, build.as_bytes())
}

/// The key in a [`KEY_FILE`]'s text; `None` when it isn't 64 hex.
#[must_use]
pub fn parse_key(text: &str) -> Option<[u8; 32]> {
    let mut key = [0u8; 32];
    hex::decode_to_slice(text.trim(), &mut key).ok()?;
    Some(key)
}

/// The sha256 of `bytes`, in lowercase hex.
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(sha2::Sha256::digest(bytes))
}

/// The build the hub adopted from the cache, kept next to its cloud
/// build as [`sidecar_path`]: what a machine needs to fetch it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedBuild {
    /// The build id
    pub build: String,
    /// The commit it was built from
    pub commit: String,
    /// The sha256 of the unpacked binary, in hex
    pub sha256: String,
    /// The runner machine whose cache holds it
    pub runner: String,
    /// The bearer that opens it ([`capability`])
    pub capability: String,
    /// Where machines get it, as the boot fact `build source` says:
    /// `provider` or `provider (delta)`; `None` for the runner's cache
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// Where the hub keeps the [`CachedBuild`] of its cloud build at `binary`.
#[must_use]
pub fn sidecar_path(binary: &std::path::Path) -> PathBuf {
    let mut name = binary.file_name().unwrap_or_default().to_os_string();
    name.push(".cache.json");
    binary.with_file_name(name)
}

#[cfg(test)]
mod tests;
