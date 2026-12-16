//! Row keys; the formats are in the [module docs](super#key-formats).

use super::{ReleaseFeedError, ReleaseKind, ReleaseRecord};

pub(super) const TIME_PREFIX: &[u8] = b"t/";
pub(super) const DUE_PREFIX: &[u8] = b"p/";
pub(super) const RECORD_PREFIX: &[u8] = b"c/";

/// `sha` checked as a commit id: 4 to 64 hex digits.
pub(super) fn checked(sha: &str) -> Result<&str, ReleaseFeedError> {
    let valid = (4..=64).contains(&sha.len()) && sha.bytes().all(|b| b.is_ascii_hexdigit());
    if valid {
        Ok(sha)
    } else {
        Err(ReleaseFeedError::InvalidCommit(sha.to_string()))
    }
}

pub(super) fn record(sha: &str) -> Vec<u8> {
    format!("c/{sha}").into_bytes()
}

pub(super) fn time(landed_ms: u64, sha: &str) -> Vec<u8> {
    format!("t/{landed_ms:020}/{sha}").into_bytes()
}

pub(super) fn kind_prefix(kind: ReleaseKind) -> Vec<u8> {
    format!("k/{kind}/").into_bytes()
}

pub(super) fn kind(kind: ReleaseKind, landed_ms: u64, sha: &str) -> Vec<u8> {
    format!("k/{kind}/{landed_ms:020}/{sha}").into_bytes()
}

pub(super) fn due(due_ms: u64, sha: &str) -> Vec<u8> {
    format!("p/{due_ms:020}/{sha}").into_bytes()
}

/// The first `p/` key past every record due at `now_ms`.
pub(super) fn due_after(now_ms: u64) -> Vec<u8> {
    format!("p/{:020}", now_ms.saturating_add(1)).into_bytes()
}

/// Every index row `record` has: its time, its kind and, while it waits
/// for a model, its due time.
pub(super) fn index_of(record: &ReleaseRecord) -> Vec<Vec<u8>> {
    let sha = &record.merge_commit;
    let mut keys = vec![
        time(record.landed_ms, sha),
        kind(record.kind, record.landed_ms, sha),
    ];
    if let Some(retry) = record.reclassify {
        keys.push(due(retry.due_ms, sha));
    }
    keys
}

/// The commit an index key ends in.
pub(super) fn commit_of(key: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(key).ok()?;
    text.rsplit('/').next().filter(|sha| !sha.is_empty())
}
