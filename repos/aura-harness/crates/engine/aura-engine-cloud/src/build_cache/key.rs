//! What a cloud build is keyed by (`docs/aura-in-the-cloud.md` §3).
//!
//! A build is asked for by its [`BuildKey`]: the commit, the source delta
//! on top of it (for a dirty tree), and the folder of the repo it is
//! built in. The triple and profile are fixed by
//! `scripts/build-cloud-binary.sh` (x86_64 Linux with glibc at most 2.39,
//! the `cloud-dev` profile) and the toolchain by the commit's
//! `rust-toolchain.toml`, so a commit names them; each record keeps the
//! toolchain's fingerprint as provenance ([`super::BuildRecord::toolchain`]).
//! The build id stays the first 16 hex of the binary's blake3, the id the
//! hub and nodes compare.
//!
//! ## Invariants
//!
//! - A commit is 40 lowercase hex, a delta's hash 64; the folder is
//!   relative, without `..`. A key that breaks any of these is refused
//!   before it names a file or reaches a shell.
//! - [`BuildKey::id`] is a function of the key alone, so asking twice for
//!   one build is one request.

use serde::{Deserialize, Serialize};

/// The target every cloud build is made for.
pub const TRIPLE: &str = "x86_64-unknown-linux-gnu";
/// The profile the provider builds with (`build-cloud-binary.sh`'s
/// default).
pub const PROFILE: &str = "cloud-dev";

/// What a cloud build is made from.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BuildKey {
    /// The full commit
    pub commit: String,
    /// The blake3 of the source delta on top of `commit`, in hex; `None`
    /// for the commit alone
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
    /// The folder, relative to the repo's top, the build is made in
    pub dir: String,
}

impl BuildKey {
    /// The key of `commit` alone, built in `dir`.
    #[must_use]
    pub fn commit(commit: impl Into<String>, dir: impl Into<String>) -> Self {
        Self {
            commit: commit.into(),
            delta: None,
            dir: clean_dir(&dir.into()),
        }
    }

    /// The key of `commit` with the source delta `delta` (its bytes) on
    /// top, built in `dir`.
    #[must_use]
    pub fn with_delta(commit: impl Into<String>, delta: &[u8], dir: impl Into<String>) -> Self {
        Self {
            commit: commit.into(),
            delta: Some(blake3::hash(delta).to_hex().to_string()),
            dir: clean_dir(&dir.into()),
        }
    }

    /// Whether every part is well formed.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        is_commit(&self.commit)
            && self.delta.as_deref().is_none_or(is_hash)
            && is_safe_dir(&self.dir)
    }

    /// The request id of this key: the first 16 hex of a blake3 over its
    /// parts, the same for every hub that asks.
    #[must_use]
    pub fn id(&self) -> String {
        let text = format!(
            "aura-build:{TRIPLE}:{PROFILE}:{}:{}:{}",
            self.commit,
            self.delta.as_deref().unwrap_or(""),
            self.dir
        );
        blake3::hash(text.as_bytes()).to_hex()[..16].to_string()
    }

    /// How it reads in a boot line: the short commit, with the delta's.
    #[must_use]
    pub fn shown(&self) -> String {
        let commit = self.commit.get(..12).unwrap_or(&self.commit);
        match &self.delta {
            Some(delta) => format!("{commit} + delta {}", delta.get(..8).unwrap_or(delta)),
            None => commit.to_string(),
        }
    }
}

/// Whether `text` is a full commit in lowercase hex.
#[must_use]
pub fn is_commit(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `text` is a blake3 hash in lowercase hex.
#[must_use]
pub fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `dir` is a folder relative to a repo's top: no leading `/`,
/// no `..` or empty part, nothing but plain names. Empty is the top.
#[must_use]
pub fn is_safe_dir(dir: &str) -> bool {
    dir.is_empty()
        || dir.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        })
}

/// `dir` without leading `./`, or `/` at either end.
fn clean_dir(dir: &str) -> String {
    let dir = dir.trim_matches('/').trim_start_matches("./");
    if dir == "." { "" } else { dir }.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn a_key_is_valid_only_when_every_part_is() {
        assert!(BuildKey::commit(COMMIT, "repos/aura-harness").is_valid());
        assert!(BuildKey::commit(COMMIT, "").is_valid());
        assert!(BuildKey::with_delta(COMMIT, b"changes", "proj").is_valid());
        for bad in [
            BuildKey::commit("abc", "proj"),
            BuildKey::commit(COMMIT.to_uppercase(), "proj"),
            BuildKey::commit(COMMIT, "../etc"),
            BuildKey::commit(COMMIT, "a/../b"),
            BuildKey::commit(COMMIT, "a b"),
            BuildKey {
                delta: Some("zz".into()),
                ..BuildKey::commit(COMMIT, "proj")
            },
        ] {
            assert!(!bad.is_valid(), "{bad:?}");
        }
    }

    #[test]
    fn the_id_is_the_keys_alone() {
        let a = BuildKey::commit(COMMIT, "./proj/");
        let b = BuildKey::commit(COMMIT, "proj");
        assert_eq!(a, b);
        assert_eq!(a.id(), b.id());
        assert_eq!(a.id().len(), 16);
        let dirty = BuildKey::with_delta(COMMIT, b"changes", "proj");
        assert_ne!(dirty.id(), a.id());
        assert_eq!(
            dirty.id(),
            BuildKey::with_delta(COMMIT, b"changes", "proj").id()
        );
        assert_ne!(
            dirty.id(),
            BuildKey::with_delta(COMMIT, b"other", "proj").id()
        );
        assert_eq!(dirty.shown().len(), 12 + " + delta ".len() + 8);
    }

    #[test]
    fn a_key_round_trips_and_a_commit_has_no_delta_field() {
        let key = BuildKey::commit(COMMIT, "proj");
        let json = serde_json::to_string(&key).expect("json");
        assert!(!json.contains("delta"), "{json}");
        assert_eq!(serde_json::from_str::<BuildKey>(&json).expect("back"), key);
        let dirty = BuildKey::with_delta(COMMIT, b"x", "proj");
        let json = serde_json::to_string(&dirty).expect("json");
        assert_eq!(
            serde_json::from_str::<BuildKey>(&json).expect("back"),
            dirty
        );
    }
}
