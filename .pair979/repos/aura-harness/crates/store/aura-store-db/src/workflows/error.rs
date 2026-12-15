//! The errors of [`super::WorkflowStore`].

use crate::seal::SealError;
use aura_core_workflows::WorkflowVersion;

/// Why a workflow store call failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WorkflowStoreError {
    /// The database was opened without this column family.
    #[error("missing column family {0}")]
    MissingColumnFamily(&'static str),
    /// `RocksDB` failed.
    #[error("{context}: {source}")]
    Rocks {
        context: String,
        #[source]
        source: rocksdb::Error,
    },
    /// A value could not be encoded or decoded.
    #[error("{context}: {source}")]
    Serde {
        context: String,
        #[source]
        source: serde_json::Error,
    },
    /// A value could not be sealed or opened.
    #[error("{context}: {source}")]
    Seal {
        context: String,
        #[source]
        source: SealError,
    },
    /// A run's events don't start with `Started`.
    #[error("run {0} has no start event")]
    NoStart(String),
}

/// Why a save of a workflow's graph was refused.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// The workflow changed since the version the save was based on.
    #[error("workflow changed: it is at {current}")]
    Stale { current: WorkflowVersion },
    /// There is no such workflow.
    #[error("no such workflow")]
    Missing,
    /// The store failed.
    #[error(transparent)]
    Store(#[from] WorkflowStoreError),
}
