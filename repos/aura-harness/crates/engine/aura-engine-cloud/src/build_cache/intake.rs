//! Taking in a build a hub pushed (`AURA_BUILD_SOURCE=cloud`,
//! `docs/aura-in-the-cloud.md` P1).
//!
//! A hub whose build the cache lacks uploads it once, through boxd's file
//! calls, as two files in [`INCOMING_FOLDER`]: the packed build, then a
//! [`PushedManifest`] naming its id, sha256 and packed size. The runner's
//! node takes it in on the first request for that build
//! ([`CacheStore::take_pushed`]), so the node stays the cache's only
//! writer and no new route or credential exists for pushing.
//!
//! ## Invariants
//!
//! - A pushed build is served only once its packed size is the
//!   manifest's, its blake3 digest is its id and its sha256 the
//!   manifest's. One that fails a check is deleted; one still arriving
//!   (its size short of the manifest's) is left for a later request.
//! - It is moved into place by a rename and indexed only once whole, as a
//!   published build is, with [`BuildOrigin::Pushed`], no commit and no
//!   folder, so adoption by commit never takes it.
//! - Two requests for one pushed build check it once ([`CacheStore`]'s
//!   intake lock).
//! - Only a build id names the files: never a path from a request.

use std::io::ErrorKind;

use serde::{Deserialize, Serialize};

use super::store::{unpack, CacheStore};
use super::{is_build_id, is_sha256, sha256_hex, BuildOrigin, BuildRecord, MAX_PACKED_DOWNLOAD};

/// The folder in the cache's folder that pushed builds arrive in.
pub const INCOMING_FOLDER: &str = "incoming";
/// Most bytes a pushed build may unpack to.
pub const MAX_BINARY: u64 = 1024 * 1024 * 1024;

/// What a hub says of the build it pushed, written after the build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushedManifest {
    /// The build id: the first 16 hex of its blake3 hash
    pub build: String,
    /// The sha256 of the unpacked binary, in hex
    pub sha256: String,
    /// The packed file's size
    pub packed_size: u64,
}

/// The packed build `build`'s path, relative to the cache's folder, as
/// a hub pushes it.
#[must_use]
pub fn incoming_packed(build: &str) -> String {
    format!("{INCOMING_FOLDER}/{build}.gz")
}

/// The manifest of pushed build `build`'s path, relative to the cache's
/// folder.
#[must_use]
pub fn incoming_manifest(build: &str) -> String {
    format!("{INCOMING_FOLDER}/{build}.json")
}

/// Why a pushed build was refused.
fn refused(message: impl Into<String>) -> std::io::Error {
    std::io::Error::new(ErrorKind::InvalidData, message.into())
}

impl CacheStore {
    /// Build `build`'s record: the one the index has, else the pushed
    /// build taken in now. `None` when neither is there (or a push of it
    /// is still arriving). Blocking.
    ///
    /// # Errors
    /// A pushed build that fails its checks (it is deleted), or a cache
    /// that can't be read or written.
    pub fn take_pushed(&self, build: &str, now_ms: u64) -> std::io::Result<Option<BuildRecord>> {
        if !is_build_id(build) {
            return Ok(None);
        }
        if let Some(record) = self.get(build) {
            return Ok(Some(record));
        }
        let _held = self.intake_lock.lock();
        // Another request may have taken it in while this one waited.
        if let Some(record) = self.get(build) {
            return Ok(Some(record));
        }
        let Some(manifest) = self.manifest(build)? else {
            return Ok(None);
        };
        let packed_path = self.dir().join(incoming_packed(build));
        let size = match std::fs::metadata(&packed_path) {
            Ok(meta) => meta.len(),
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err),
        };
        if size != manifest.packed_size {
            return Ok(None);
        }
        let record = match self.check(&manifest, now_ms) {
            Ok(record) => record,
            Err(err) => {
                self.discard(build);
                return Err(err);
            }
        };
        std::fs::rename(&packed_path, self.packed_path(build))?;
        let record = self.keep(record)?;
        let _ = std::fs::remove_file(self.dir().join(incoming_manifest(build)));
        tracing::info!(build = %build, size = record.size, "took in a pushed aura build");
        Ok(Some(record))
    }

    /// The manifest of pushed build `build`, when there is one; a
    /// manifest that doesn't read, or names another build, is refused and
    /// the push deleted.
    fn manifest(&self, build: &str) -> std::io::Result<Option<PushedManifest>> {
        let bytes = match std::fs::read(self.dir().join(incoming_manifest(build))) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(err),
        };
        let manifest = serde_json::from_slice::<PushedManifest>(&bytes)
            .ok()
            .filter(|m| m.build == build && is_sha256(&m.sha256));
        if manifest.is_none() {
            self.discard(build);
            return Err(refused(format!(
                "the manifest of pushed build {build} doesn't read"
            )));
        }
        Ok(manifest)
    }

    /// The record of the pushed build `manifest` names, once it passes
    /// its checks.
    fn check(&self, manifest: &PushedManifest, now_ms: u64) -> std::io::Result<BuildRecord> {
        let build = &manifest.build;
        if manifest.packed_size > MAX_PACKED_DOWNLOAD {
            return Err(refused(format!(
                "pushed build {build} is over {MAX_PACKED_DOWNLOAD} bytes packed"
            )));
        }
        let packed = std::fs::read(self.dir().join(incoming_packed(build)))?;
        let binary = unpack(&packed, MAX_BINARY)
            .map_err(|err| refused(format!("pushed build {build} doesn't unpack: {err}")))?;
        let digest = crate::fleet::build_digest(&binary);
        if &digest != build {
            return Err(refused(format!("pushed build {build} has digest {digest}")));
        }
        if sha256_hex(&binary) != manifest.sha256 {
            return Err(refused(format!(
                "pushed build {build}'s sha256 isn't its manifest's"
            )));
        }
        Ok(BuildRecord {
            build: build.clone(),
            commit: String::new(),
            sha256: manifest.sha256.clone(),
            size: binary.len() as u64,
            packed_size: packed.len() as u64,
            published_ms: now_ms,
            used_ms: now_ms,
            dir: String::new(),
            origin: BuildOrigin::Pushed,
            delta: None,
            toolchain: None,
            attestation: None,
        })
    }

    /// Delete pushed build `build`'s files; one already gone is fine.
    fn discard(&self, build: &str) {
        for file in [incoming_packed(build), incoming_manifest(build)] {
            let _ = std::fs::remove_file(self.dir().join(file));
        }
    }
}

#[cfg(test)]
#[path = "intake_tests.rs"]
mod tests;
