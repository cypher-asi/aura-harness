//! [`Store`]: what a store declares about itself in its own module, so
//! adding one changes no shared line ([`super::stores`] lists them in a
//! file merged by union), and [`Opening`]: what the app hands every store
//! to open its [`Domain`] with.

use super::Domain;
use aura_core_types::RecordEntry;
use aura_db::Table;
use aura_store_db::RocksStore;
use std::path::Path;
use std::sync::Arc;

/// How the app turns a record entry into the trace store's record row,
/// so a step that repeats its entry is kept as a reference to it (D6).
pub type RecordRowOf = fn(&RecordEntry) -> Option<Vec<u8>>;

/// A store the sync copies besides the record, as its module declares it.
#[derive(Clone, Copy)]
pub struct Store {
    /// Its name in verify's report and the logs, as its domain gives it
    pub name: &'static str,
    /// Its tables, with the codes `aura_db::ASSIGNED` gave them
    pub tables: &'static [Table],
    /// Its domain, opened with what the app has
    pub open: fn(&Opening<'_>) -> Arc<dyn Domain>,
}

impl Store {
    /// The lowest code of its tables: the app opens stores in this order,
    /// which is section 7.1's.
    #[must_use]
    pub fn first_code(&self) -> i16 {
        self.tables
            .iter()
            .map(|table| table.code())
            .min()
            .unwrap_or(i16::MAX)
    }
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Store")
            .field("name", &self.name)
            .field("tables", &self.tables)
            .finish_non_exhaustive()
    }
}

/// What a store opens its domain from: the same for every store. A store
/// needing something new adds a field here, a change to the shared code.
#[derive(Clone, Copy)]
pub struct Opening<'a> {
    /// The local store
    pub store: &'a Arc<RocksStore>,
    /// The data dir it lives in, with the stores kept as files
    pub data_dir: &'a Path,
    /// The hub's cloud home (`AURA_HOME/cloud`)
    pub cloud_home: &'a Path,
    /// Whether `store` is a RocksDB secondary (`aura db verify`), which
    /// takes no snapshot
    pub secondary: bool,
    /// The traces' record rows ([`RecordRowOf`])
    pub record_row: RecordRowOf,
}

impl std::fmt::Debug for Opening<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Opening")
            .field("data_dir", &self.data_dir)
            .field("cloud_home", &self.cloud_home)
            .field("secondary", &self.secondary)
            .finish_non_exhaustive()
    }
}

/// Every store of `stores` opened from `at`, in [`Store::first_code`]
/// order.
#[must_use]
pub fn open_all(stores: &[&Store], at: &Opening<'_>) -> Vec<Arc<dyn Domain>> {
    let mut ordered: Vec<&Store> = stores.to_vec();
    ordered.sort_by_key(|store| store.first_code());
    ordered.iter().map(|store| (store.open)(at)).collect()
}
