//! [`Families`]: a domain of whole RocksDB column families, each row a
//! family's key and opened value, as stored. For stores that are a family
//! or a few whose structure the copy needn't know: the agent settings,
//! the memories, the channels and the like. Each [`FamilyGroup`] is one
//! store of section 7.1's order.

use super::{Domain, LocalRow};
use aura_db::Table;
use aura_store_db::{cf, RocksStore};
use std::sync::Arc;

/// Which column family goes in which table.
pub type FamilyTable = (&'static str, Table);

/// One store made of whole column families.
#[derive(Debug)]
pub struct FamilyGroup {
    /// Its name in verify's report and the logs
    pub name: &'static str,
    pub families: &'static [FamilyTable],
    /// The tables of `families`, in their order
    pub tables: &'static [Table],
}

/// The agent settings: each agent's capability ledger and each user's
/// tool permission defaults.
pub const SETTINGS: FamilyGroup = FamilyGroup {
    name: "settings",
    families: &[
        (cf::RUNTIME_CAPABILITIES, Table::RuntimeCapabilities),
        (cf::USER_TOOL_DEFAULTS, Table::UserToolDefaults),
    ],
    tables: &[Table::RuntimeCapabilities, Table::UserToolDefaults],
};

/// Each agent's memories (#201's `agent_memories`): the hub's are folded
/// from its record, so the record's copy holds them too, but the index is
/// what the app reads. The node's memory families wait for phase 6.
pub const MEMORIES: FamilyGroup = FamilyGroup {
    name: "memories",
    families: &[(cf::AGENT_MEMORIES, Table::AgentMemories)],
    tables: &[Table::AgentMemories],
};

/// The channels: each channel with its slug and project links, its
/// members and their reverse index, and its posts.
pub const CHANNELS: FamilyGroup = FamilyGroup {
    name: "channels",
    families: &[
        (cf::CHANNELS, Table::Channels),
        (cf::CHANNEL_MEMBERS, Table::ChannelMembers),
        (cf::CHANNEL_POSTS, Table::ChannelPosts),
    ],
    tables: &[Table::Channels, Table::ChannelMembers, Table::ChannelPosts],
};

/// The workflows (#238): each definition with its versions and schedule,
/// its runs, and their events.
pub const WORKFLOWS: FamilyGroup = FamilyGroup {
    name: "workflows",
    families: &[
        (cf::WORKFLOWS, Table::Workflows),
        (cf::WORKFLOW_RUNS, Table::WorkflowRuns),
        (cf::WORKFLOW_RUN_EVENTS, Table::WorkflowRunEvents),
    ],
    tables: &[
        Table::Workflows,
        Table::WorkflowRuns,
        Table::WorkflowRunEvents,
    ],
};

/// Every group, in section 7.1's order.
pub const GROUPS: &[&FamilyGroup] = &[&SETTINGS, &MEMORIES, &CHANNELS, &WORKFLOWS];

/// Whole column families of one local store, as one domain.
pub struct Families {
    store: Arc<RocksStore>,
    group: &'static FamilyGroup,
}

impl Families {
    /// The families of `group` in `store`.
    #[must_use]
    pub const fn new(store: Arc<RocksStore>, group: &'static FamilyGroup) -> Self {
        Self { store, group }
    }
}

impl Domain for Families {
    fn name(&self) -> &'static str {
        self.group.name
    }

    fn tables(&self) -> &'static [Table] {
        self.group.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let mut rows = Vec::new();
        for &(family, table) in self.group.families {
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
    use std::collections::HashSet;

    #[test]
    fn each_groups_tables_are_its_families_tables_and_no_table_is_shared() {
        let mut seen = HashSet::new();
        for group in GROUPS {
            let listed: Vec<Table> = group.families.iter().map(|&(_, table)| table).collect();
            assert_eq!(listed, group.tables, "{}", group.name);
            for table in group.tables {
                assert!(seen.insert(*table), "{table:?} is in two groups");
            }
        }
    }
}
