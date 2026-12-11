//! The node's word for each build it keeps: an attestation the hub
//! checks before it adopts a build, made with a key no build can reach.
//!
//! A build runs code from the tree it builds, so nothing a build could
//! have written may decide what the hub adopts. The cache's index is
//! written only by the node, and every record the node keeps carries
//! [`super::BuildRecord::attestation`]: the keyed blake3 of a fixed
//! statement of the record ([`attest`]) under the cache's attestation
//! key, [`ATTEST_KEY_FILE`].
//!
//! ## Invariants
//!
//! - The key is 32 random bytes in hex, mode 0600, in the cache's folder,
//!   which builds can't read or write: they run as another user with the
//!   node's home hidden (`jail.rs`). It is a file of its own, made after
//!   builds stopped running as the node's user, so no earlier build could
//!   have read it.
//! - The statement covers what adoption relies on: the build id, its
//!   sha256 and size, the commit, the delta, the folder, the origin and
//!   the toolchain. Use times are left out, so serving a build doesn't
//!   change its attestation.
//! - Only the node and the hub (through boxd's authenticated file calls)
//!   read the key. A record without a valid attestation is a miss.

use serde::Serialize;

use super::{BuildOrigin, BuildRecord, CacheIndex};

/// The attestation key's file in the cache's folder.
pub const ATTEST_KEY_FILE: &str = "attest-key";

/// What an attestation covers, in a fixed order.
#[derive(Serialize)]
struct Statement<'a> {
    context: &'static str,
    build: &'a str,
    sha256: &'a str,
    size: u64,
    commit: &'a str,
    delta: Option<&'a str>,
    dir: &'a str,
    origin: BuildOrigin,
    toolchain: Option<&'a str>,
}

/// The statement [`attest`] signs: names the version, so a later format
/// never verifies as this one.
fn statement(record: &BuildRecord) -> Vec<u8> {
    let statement = Statement {
        context: "aura build attestation v1",
        build: &record.build,
        sha256: &record.sha256,
        size: record.size,
        commit: &record.commit,
        delta: record.delta.as_deref(),
        dir: &record.dir,
        origin: record.origin,
        toolchain: record.toolchain.as_deref(),
    };
    // Serializing borrowed strings and numbers can't fail.
    serde_json::to_vec(&statement).unwrap_or_default()
}

/// `record`'s attestation under `key`, in hex.
#[must_use]
pub fn attest(key: &[u8; 32], record: &BuildRecord) -> String {
    blake3::keyed_hash(key, &statement(record))
        .to_hex()
        .to_string()
}

/// Whether `record` carries a valid attestation under `key`, compared in
/// constant time.
#[must_use]
pub fn is_attested(key: &[u8; 32], record: &BuildRecord) -> bool {
    let Some(given) = record
        .attestation
        .as_deref()
        .and_then(|hex| blake3::Hash::from_hex(hex).ok())
    else {
        return false;
    };
    // `blake3::Hash`'s equality is constant-time.
    given == blake3::keyed_hash(key, &statement(record))
}

impl CacheIndex {
    /// This index with only the records attested under `key`: what a
    /// hub may adopt, and what the node counts as built.
    #[must_use]
    pub fn attested(&self, key: &[u8; 32]) -> Self {
        Self {
            version: self.version,
            builds: self
                .builds
                .iter()
                .filter(|record| is_attested(key, record))
                .cloned()
                .collect(),
            building: self.building.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> BuildRecord {
        BuildRecord {
            build: "0123456789abcdef".into(),
            commit: "a".repeat(40),
            sha256: "b".repeat(64),
            size: 10,
            packed_size: 5,
            published_ms: 1,
            used_ms: 1,
            dir: "repos/aura-harness".into(),
            origin: BuildOrigin::Published,
            delta: None,
            toolchain: Some("0011223344556677".into()),
            attestation: None,
        }
    }

    #[test]
    fn an_attested_record_verifies_until_anything_it_covers_changes() {
        let key = [7u8; 32];
        let mut signed = record();
        signed.attestation = Some(attest(&key, &signed));
        assert!(is_attested(&key, &signed));
        assert!(!is_attested(&[8u8; 32], &signed), "another key");
        let mut used = signed.clone();
        used.used_ms = 99;
        used.packed_size = 6;
        assert!(is_attested(&key, &used), "use times aren't covered");
        let changes: [fn(&mut BuildRecord); 8] = [
            |r| r.build = "fedcba9876543210".into(),
            |r| r.sha256 = "c".repeat(64),
            |r| r.size = 11,
            |r| r.commit = "d".repeat(40),
            |r| r.delta = Some("e".repeat(64)),
            |r| r.dir = "elsewhere".into(),
            |r| r.origin = BuildOrigin::Requested,
            |r| r.toolchain = None,
        ];
        for change in changes {
            let mut forged = signed.clone();
            change(&mut forged);
            assert!(!is_attested(&key, &forged), "{forged:?}");
        }
    }

    #[test]
    fn a_record_without_a_valid_attestation_is_left_out() {
        let key = [7u8; 32];
        let mut signed = record();
        signed.attestation = Some(attest(&key, &signed));
        let mut garbage = record();
        garbage.build = "1111111111111111".into();
        garbage.attestation = Some("not hex".into());
        let mut unsigned = record();
        unsigned.build = "2222222222222222".into();
        let index = CacheIndex {
            builds: vec![signed.clone(), garbage, unsigned],
            ..CacheIndex::default()
        };
        assert_eq!(index.attested(&key).builds, vec![signed]);
    }
}
