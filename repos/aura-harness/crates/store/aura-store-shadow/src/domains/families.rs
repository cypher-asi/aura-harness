//! [`Families`]: a domain of whole RocksDB column families, each row a
//! family's key and opened value, as stored. For stores that are a family
//! or a few with no structure the copy needs to know about: the agent
//! settings (`runtime_capabilities`, `user_tool_defaults`) and the like.

use super::{Domain, LocalRow};
use aura_db::Table;
use aura_store_db::{cf, RocksStore};
use std::sync::Arc;

/// Which column family goes in which table.
pub type FamilyTable = (&'static str, Table);

/// The agent settings: each agent's capability ledger and each user's
/// tool permission defaults.
pub const SETTINGS: &[FamilyTable] = &[
    (cf::RUNTIME_CAPABILITIES, Table::RuntimeCapabilities),
    (cf::USER_TOOL_DEFAULTS, Table::UserToolDefaults),
];

/// The tables of [`SETTINGS`], as [`Domain::tables`] gives them.
const SETTINGS_TABLES: &[Table] = &[Table::RuntimeCapabilities, Table::UserToolDefaults];

/// Whole column families of one local store, as one domain.
pub struct Families {
    store: Arc<RocksStore>,
    name: &'static str,
    families: &'static [FamilyTable],
    tables: &'static [Table],
}

impl Families {
    /// The agent settings of `store` ([`SETTINGS`]).
    #[must_use]
    pub const fn settings(store: Arc<RocksStore>) -> Self {
        Self {
            store,
            name: "settings",
            families: SETTINGS,
            tables: SETTINGS_TABLES,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_tables_are_its_families_tables() {
        let tables: Vec<Table> = SETTINGS.iter().map(|&(_, table)| table).collect();
        assert_eq!(tables, SETTINGS_TABLES);
    }
}
