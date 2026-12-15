//! The agent settings: each agent's capability ledger and each user's
//! tool permission defaults, each a column family copied as stored
//! ([`Families`]).

use crate::domains::{Domain, Families, FamilyTable, Opening, Store};
use aura_db::Table;
use aura_store_db::{cf, RocksStore};
use std::sync::Arc;

/// Each agent's runtime capability ledger, keyed by agent id.
pub const RUNTIME_CAPABILITIES: Table = Table::new(4, "runtime_capabilities");
/// Each user's tool permission defaults, keyed by user id.
pub const USER_TOOL_DEFAULTS: Table = Table::new(5, "user_tool_defaults");

/// Which family goes in which table.
pub const FAMILIES: &[FamilyTable] = &[
    (cf::RUNTIME_CAPABILITIES, RUNTIME_CAPABILITIES),
    (cf::USER_TOOL_DEFAULTS, USER_TOOL_DEFAULTS),
];

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "settings",
    tables: &[RUNTIME_CAPABILITIES, USER_TOOL_DEFAULTS],
    open,
};

/// The agent settings of `store`.
#[must_use]
pub fn of_store(store: Arc<RocksStore>) -> Families {
    Families::new(store, STORE.name, FAMILIES, STORE.tables)
}

fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    Arc::new(of_store(Arc::clone(at.store)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_are_the_families_tables() {
        let tables: Vec<Table> = FAMILIES.iter().map(|&(_, table)| table).collect();
        assert_eq!(tables, STORE.tables);
    }
}
