//! Build requests: a hub asks the build provider for a build it lacks
//! (`docs/aura-in-the-cloud.md` P2).
//!
//! As with a push (`intake.rs`), the hub writes files into the cache's
//! folder through boxd's file calls, and the provider's node is the only
//! one that acts on them, so no route or credential exists for asking:
//!
//! 1. for a dirty tree, the packed source delta (`delta.rs`'s tar), at
//!    [`delta_path`], and for commits origin lacks, a git bundle of them
//!    whose `HEAD` is the commit (as `crate::delta::bundle_since_rev`
//!    makes it with `HEAD`), at [`bundle_path`];
//! 2. last, the [`BuildRequest`] at [`request_path`], named by its key's
//!    id, so it is never read before its files are whole.
//!
//! The provider builds pending requests oldest first (`publish.rs`) and
//! writes a [`RequestOutcome`] at [`outcome_path`], which the hub polls.
//!
//! ## Invariants
//!
//! - A request is acted on only when its key is valid and its file's name
//!   is its key's id; anything else gets a failed outcome and is never
//!   built.
//! - A delta is applied only when its blake3 is the key's.
//! - An outcome is final for its key: a failed one isn't built again
//!   until the hub deletes it to ask again.
//! - Only ids name files: never a path from a request.

use std::io::ErrorKind;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::is_build_id;
use super::key::BuildKey;
use super::store::CacheStore;

/// The folder in the cache's folder requests arrive in.
pub const REQUESTS_FOLDER: &str = "requests";
/// Most bytes of a delta or bundle the provider reads.
pub const MAX_REQUEST_FILE: u64 = 64 * 1024 * 1024;

/// A hub's ask for one build.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildRequest {
    /// What to build
    pub key: BuildKey,
    /// Whether a bundle of commits origin lacks comes with it
    #[serde(default)]
    pub bundle: bool,
    /// When it was asked for, in ms since the epoch
    pub requested_ms: u64,
}

/// How a request ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RequestOutcome {
    /// Built and kept: the build's id
    Built {
        /// The build id
        build: String,
    },
    /// Not built, and why
    Failed {
        /// Why
        why: String,
    },
}

/// The request with id `id`, relative to the cache's folder.
#[must_use]
pub fn request_path(id: &str) -> String {
    format!("{REQUESTS_FOLDER}/{id}.json")
}

/// The source delta of request `id`, relative to the cache's folder.
#[must_use]
pub fn delta_path(id: &str) -> String {
    format!("{REQUESTS_FOLDER}/{id}.delta.tar.gz")
}

/// The bundle of request `id`, relative to the cache's folder.
#[must_use]
pub fn bundle_path(id: &str) -> String {
    format!("{REQUESTS_FOLDER}/{id}.bundle")
}

/// The outcome of request `id`, relative to the cache's folder.
#[must_use]
pub fn outcome_path(id: &str) -> String {
    format!("{REQUESTS_FOLDER}/{id}.outcome.json")
}

impl CacheStore {
    /// The requests waiting for a build, oldest first. One that is
    /// malformed is failed here and left out. Blocking.
    #[must_use]
    pub fn pending_requests(&self) -> Vec<(String, BuildRequest)> {
        let Ok(entries) = std::fs::read_dir(self.dir().join(REQUESTS_FOLDER)) else {
            return Vec::new();
        };
        let mut pending: Vec<(String, BuildRequest)> = entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name().into_string().ok()?;
                let id = name.strip_suffix(".json")?;
                (is_build_id(id) && self.request_outcome(id).is_none()).then(|| id.to_string())
            })
            .filter_map(|id| self.read_request(&id).map(|request| (id, request)))
            .collect();
        pending.sort_by_key(|(_, request)| request.requested_ms);
        pending
    }

    /// Request `id`, when it reads and names itself; failed otherwise.
    fn read_request(&self, id: &str) -> Option<BuildRequest> {
        let bytes = std::fs::read(self.dir().join(request_path(id))).ok()?;
        let request = serde_json::from_slice::<BuildRequest>(&bytes)
            .ok()
            .filter(|request| request.key.is_valid() && request.key.id() == id);
        if request.is_none() {
            let why = "the request doesn't read, or isn't named by its key".to_string();
            if let Err(err) = self.finish_request(id, &RequestOutcome::Failed { why }) {
                tracing::warn!(%id, error = %err, "could not fail a malformed build request");
            }
        }
        request
    }

    /// How request `id` ended, when it has.
    #[must_use]
    pub fn request_outcome(&self, id: &str) -> Option<RequestOutcome> {
        let bytes = std::fs::read(self.dir().join(outcome_path(id))).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Write request `id`'s outcome and drop its delta and bundle.
    ///
    /// # Errors
    /// The outcome can't be written.
    pub fn finish_request(&self, id: &str, outcome: &RequestOutcome) -> std::io::Result<()> {
        let bytes = serde_json::to_vec(outcome).map_err(std::io::Error::other)?;
        super::store::write_replacing(&self.dir().join(outcome_path(id)), &bytes)?;
        for file in [delta_path(id), bundle_path(id)] {
            // Gone already is fine: a commit has neither.
            let _ = std::fs::remove_file(self.dir().join(file));
        }
        Ok(())
    }

    /// The source delta of `request` (id `id`), checked against its key;
    /// `Ok(None)` when it has none.
    ///
    /// # Errors
    /// The key names a delta that is missing, too large or not the one
    /// it names.
    pub fn request_delta(
        &self,
        id: &str,
        request: &BuildRequest,
    ) -> Result<Option<Vec<u8>>, String> {
        let Some(want) = &request.key.delta else {
            return Ok(None);
        };
        let path = self.dir().join(delta_path(id));
        let bytes = read_bounded(&path)?;
        let got = blake3::hash(&bytes).to_hex().to_string();
        if &got != want {
            return Err(format!("the delta's blake3 is {got}, not the key's"));
        }
        Ok(Some(bytes))
    }

    /// Where request `id`'s bundle is, when it came with one.
    #[must_use]
    pub fn request_bundle(&self, id: &str, request: &BuildRequest) -> Option<PathBuf> {
        let path = self.dir().join(bundle_path(id));
        (request.bundle && path.is_file()).then_some(path)
    }
}

/// `path`'s bytes, at most [`MAX_REQUEST_FILE`].
fn read_bounded(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let len = match std::fs::metadata(path) {
        Ok(meta) => meta.len(),
        Err(err) if err.kind() == ErrorKind::NotFound => {
            return Err(format!("{} is missing", path.display()));
        }
        Err(err) => return Err(format!("{}: {err}", path.display())),
    };
    if len > MAX_REQUEST_FILE {
        return Err(format!(
            "{} is over {MAX_REQUEST_FILE} bytes",
            path.display()
        ));
    }
    std::fs::read(path).map_err(|err| format!("{}: {err}", path.display()))
}

#[cfg(test)]
#[path = "request_tests.rs"]
mod tests;
