//! Where the vault's rows live: the [`Rows`] backend, with
//! [`RocksRows`] for a sealed store and [`MemoryRows`] for a session
//! whose store has no key.

mod memory;
mod rocks;

pub(crate) use memory::MemoryRows;
pub(crate) use rocks::RocksRows;

use crate::error::VaultError;
use zeroize::Zeroizing;

/// The vault's two column families.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Family {
    /// `meta/`, `val/` and `vk/` rows.
    Vault,
    /// Audit events, by sequence number.
    Audit,
}

impl Family {
    pub(crate) const fn cf(self) -> &'static str {
        match self {
            Self::Vault => aura_store_db::cf::VAULT,
            Self::Audit => aura_store_db::cf::VAULT_AUDIT,
        }
    }
}

/// A key and its plain value.
pub(crate) type Row = (Vec<u8>, Zeroizing<Vec<u8>>);

/// One change in a [`Batch`].
pub(crate) enum Op {
    Put {
        family: Family,
        key: Vec<u8>,
        value: Zeroizing<Vec<u8>>,
    },
    Delete {
        family: Family,
        key: Vec<u8>,
    },
}

/// Changes written all together or not at all.
#[derive(Default)]
pub(crate) struct Batch {
    pub(crate) ops: Vec<Op>,
}

impl Batch {
    pub(crate) fn put(&mut self, family: Family, key: Vec<u8>, value: Zeroizing<Vec<u8>>) {
        self.ops.push(Op::Put { family, key, value });
    }

    pub(crate) fn delete(&mut self, family: Family, key: Vec<u8>) {
        self.ops.push(Op::Delete { family, key });
    }
}

/// Plain rows in, plain rows out: a backend seals at rest on its own.
pub(crate) trait Rows: Send + Sync {
    /// The value at `key`.
    fn get(&self, family: Family, key: &[u8]) -> Result<Option<Zeroizing<Vec<u8>>>, VaultError>;

    /// Every row whose key starts with `prefix`, in key order.
    fn scan(&self, family: Family, prefix: &[u8]) -> Result<Vec<Row>, VaultError>;

    /// The highest key in `family`.
    fn last_key(&self, family: Family) -> Result<Option<Vec<u8>>, VaultError>;

    /// Write `batch` atomically.
    fn write(&self, batch: Batch) -> Result<(), VaultError>;

    /// Whether rows outlive the process.
    fn is_persistent(&self) -> bool;
}
