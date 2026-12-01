//! [`Families`]: a domain of whole RocksDB column families, each row a
//! family's key and opened value, as stored. For stores that are a family
//! or a few with no structure the copy needs to know about: the agent
//! settings ([`super::stores::settings`]) and the like.

use super::{Domain, LocalRow};
use aura_db::Table;
use aura_store_db::RocksStore;
use std::sync::Arc;

/// Which column family goes in which table.
pub type FamilyTable = (&'static str, Table);

/// Whole column families of one local store, as one domain.
pub struct Families {
    store: Arc<RocksStore>,
    name: &'static str,
    families: &'static [FamilyTable],
    tables: &'static [Table],
}

impl Families {
    /// `families` of `store`, as the domain `name` with `tables` (those of
    /// `families`, as [`Domain::tables`] gives them).
    #[must_use]
    pub const fn new(
        store: Arc<RocksStore>,
        name: &'static str,
        families: &'static [FamilyTable],
        tables: &'static [Table],
    ) -> Self {
        Self {
            store,
            name,
            families,
            tables,
        }
    }
}

impl Domain for Families {
    fn name(&self) -> &'static str {
        self.name
    }

    fn tables(&self) -> &'static [Table] {
        self.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let mut rows = Vec::new();
        for &(family, table) in self.families {
            let values = self
                .store
                .family_values(family)
                .map_err(|e| format!("reading {family}: {e}"))?;
            rows.extend(
                values
                    .into_iter()
                    .map(|(key, plain)| LocalRow { table, key, plain }),
            );
        }
        Ok(rows)
    }
}
