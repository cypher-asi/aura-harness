//! Storage error types.

use aura_core_types::AgentId;
use thiserror::Error;

/// Storage-specific error type.
///
/// Covers all failure modes of a [`crate::ReadStore`] implementation: backend
/// I/O failures, data corruption, missing entities, and protocol violations
/// (e.g. sequence gaps).
#[derive(Error, Debug)]
pub enum StoreError {
    /// Storage backend I/O or corruption error.
    #[error("storage backend error: {0}")]
    Backend(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// Failed to serialize a value before writing to storage.
    #[error("serialization error: {0}")]
    Serialization(String),

    /// Failed to deserialize a value read from storage (possible schema drift).
    #[error("deserialization error: {0}")]
    Deserialization(String),

    /// The requested record entry does not exist at the given sequence number.
    #[error("record entry not found: agent={0}, seq={1}")]
    RecordEntryNotFound(AgentId, u64),

    /// Attempted to append a record entry at a non-contiguous sequence number.
    #[error("sequence mismatch: expected {expected}, got {actual}")]
    SequenceMismatch { expected: u64, actual: u64 },

    /// A required `RocksDB` column family handle could not be resolved.
    #[error("column family not found: {0}")]
    ColumnFamilyNotFound(String),

    /// A storage key could not be decoded (wrong length, prefix, or field).
    #[error("invalid key format: {0}")]
    InvalidKey(String),

    /// An inbox key that should exist (head < tail) is missing — indicates data corruption.
    #[error("inbox corruption: agent={agent_id}, expected seq={expected_seq}")]
    InboxCorruption {
        agent_id: AgentId,
        expected_seq: u64,
    },

    /// The agent's record may not be written here now: another writer
    /// holds it, or the canonical copy is ahead (`AURA_DB_MODE=primary`).
    /// Nothing was written.
    #[error("agent {agent_id} is read-only here: {why}")]
    ReadOnly { agent_id: AgentId, why: String },
}

impl From<serde_json::Error> for StoreError {
    fn from(err: serde_json::Error) -> Self {
        Self::Serialization(err.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_store_error_display() {
        let agent_id = AgentId::generate();

        let err = StoreError::RecordEntryNotFound(agent_id, 42);
        let display = err.to_string();
        assert!(display.contains("record entry not found"));
        assert!(display.contains("seq=42"));

        let err = StoreError::SequenceMismatch {
            expected: 10,
            actual: 5,
        };
        let display = err.to_string();
        assert!(display.contains("sequence mismatch"));
        assert!(display.contains("expected 10"));
        assert!(display.contains("got 5"));
    }

    #[test]
    fn test_store_error_serialization() {
        let err = StoreError::Serialization("invalid JSON".to_string());
        assert!(err.to_string().contains("serialization error"));
        assert!(err.to_string().contains("invalid JSON"));
    }

    #[test]
    fn test_store_error_deserialization() {
        let err = StoreError::Deserialization("missing field".to_string());
        assert!(err.to_string().contains("deserialization error"));
        assert!(err.to_string().contains("missing field"));
    }

    #[test]
    fn test_store_error_column_family_not_found() {
        let err = StoreError::ColumnFamilyNotFound("records".to_string());
        assert!(err.to_string().contains("column family not found"));
        assert!(err.to_string().contains("records"));
    }

    #[test]
    fn test_store_error_invalid_key() {
        let err = StoreError::InvalidKey("malformed key data".to_string());
        assert!(err.to_string().contains("invalid key format"));
        assert!(err.to_string().contains("malformed key data"));
    }

    #[test]
    fn test_store_error_from_serde_json() {
        // Create a serde_json error by parsing invalid JSON
        let json_err = serde_json::from_str::<serde_json::Value>("invalid json").unwrap_err();
        let store_err: StoreError = json_err.into();

        assert!(matches!(store_err, StoreError::Serialization(_)));
    }

    #[test]
    fn test_inbox_corruption() {
        let agent_id = AgentId::generate();
        let err = StoreError::InboxCorruption {
            agent_id,
            expected_seq: 7,
        };
        let display = err.to_string();
        assert!(display.contains("inbox corruption"));
        assert!(display.contains("expected seq=7"));
        assert!(display.contains(&agent_id.to_string()));
    }

    #[test]
    fn read_only_names_the_agent_and_why() {
        let agent_id = AgentId::generate();
        let err = StoreError::ReadOnly {
            agent_id,
            why: "another device holds it".to_string(),
        };
        let display = err.to_string();
        assert!(display.contains(&agent_id.to_string()), "{display}");
        assert!(display.contains("read-only"), "{display}");
        assert!(display.ends_with("another device holds it"), "{display}");
    }
}
