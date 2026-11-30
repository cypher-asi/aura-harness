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

/// Each agent's memories (#201's `agent_memories`): the hub's are folded
/// from its record, so the record's copy holds them too, but the index is
/// what the app reads. The node's memory families wait for phase 6.
pub const MEMORIES: &[FamilyTable] = &[(cf::AGENT_MEMORIES, Table::AgentMemories)];

/// The tables of [`MEMORIES`].
const MEMORIES_TABLES: &[Table] = &[Table::AgentMemories];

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

impl Families {
    /// The memories of `store` ([`MEMORIES`]).
    #[must_use]
    pub const fn memories(store: Arc<RocksStore>) -> Self {
        Self {
            store,
            name: "memories",
            families: MEMORIES,
            tables: MEMORIES_TABLES,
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
    fn each_domains_tables_are_its_families_tables() {
        for (families, tables) in [(SETTINGS, SETTINGS_TABLES), (MEMORIES, MEMORIES_TABLES)] {
            let listed: Vec<Table> = families.iter().map(|&(_, table)| table).collect();
            assert_eq!(listed, tables);
        }
    }
}
