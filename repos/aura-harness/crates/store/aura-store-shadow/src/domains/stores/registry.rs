//! [`Registry`]: the agents, projects and registry settings
//! (`agents`, `projects`, `registry_meta`), the first domain section 7
//! imports after the record.

use crate::domains::{Domain, LocalRow};
use aura_db::Table;
use aura_store_db::agents::{AgentStore, RegistrySnapshot};
use aura_store_db::RocksStore;
use std::sync::Arc;
use crate::domains::{Opening, Store};

/// The registry's agents, keyed by agent id.
pub const AGENTS: Table = Table::new(1, "agents");
/// The registry's projects, keyed by project id.
pub const PROJECTS: Table = Table::new(2, "projects");
/// The registry's settings, one row.
pub const REGISTRY_META: Table = Table::new(3, "registry_meta");

/// The store, as `super::ALL` lists it.
pub const STORE: Store = Store {
    name: "registry",
    tables: &[AGENTS, PROJECTS, REGISTRY_META],
    open,
};

/// The key of the one `registry_meta` row.
pub const META_KEY: &[u8] = b"meta";

/// The registry of one local store.
pub struct Registry {
    store: Arc<RocksStore>,
    /// Read without a snapshot: the store is a RocksDB secondary
    secondary: bool,
}

impl Registry {
    /// The registry of `store`, read from one snapshot.
    #[must_use]
    pub const fn new(store: Arc<RocksStore>) -> Self {
        Self {
            store,
            secondary: false,
        }
    }

    /// The registry of `store` opened as a RocksDB secondary, which takes
    /// no snapshot (`AgentStore::load_latest`): for `aura db verify`.
    #[must_use]
    pub const fn secondary(store: Arc<RocksStore>) -> Self {
        Self {
            store,
            secondary: true,
        }
    }

    fn load(&self) -> Result<RegistrySnapshot, String> {
        let registry = AgentStore::for_store(&self.store);
        let loaded = if self.secondary {
            registry.load_latest()
        } else {
            registry.load()
        };
        loaded.map_err(|e| e.to_string())
    }
}

impl Domain for Registry {
    fn name(&self) -> &'static str {
        STORE.name
    }

    fn tables(&self) -> &'static [Table] {
        STORE.tables
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        rows_of(&self.load()?)
    }
}

/// `snapshot` as rows: each agent by its id, each project by its id, and
/// the settings under [`META_KEY`].
fn rows_of(snapshot: &RegistrySnapshot) -> Result<Vec<LocalRow>, String> {
    let encode = |what: &str, err: serde_json::Error| format!("encoding {what}: {err}");
    let mut rows = Vec::with_capacity(snapshot.agents.len() + snapshot.projects.len() + 1);
    for agent in &snapshot.agents {
        rows.push(LocalRow {
            table: AGENTS,
            key: agent.agent_id.as_bytes().to_vec(),
            plain: serde_json::to_vec(agent).map_err(|e| encode("an agent", e))?,
        });
    }
    for project in &snapshot.projects {
        rows.push(LocalRow {
            table: PROJECTS,
            key: project.id.as_bytes().to_vec(),
            plain: serde_json::to_vec(project).map_err(|e| encode("a project", e))?,
        });
    }
    if let Some(meta) = &snapshot.meta {
        rows.push(LocalRow {
            table: REGISTRY_META,
            key: META_KEY.to_vec(),
            plain: serde_json::to_vec(meta).map_err(|e| encode("the settings", e))?,
        });
    }
    Ok(rows)
}


fn open(at: &Opening<'_>) -> Arc<dyn Domain> {
    let store = Arc::clone(at.store);
    Arc::new(if at.secondary {
        Registry::secondary(store)
    } else {
        Registry::new(store)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_store_db::agents::{derive_agent_id, AgentRecord, ProjectRecord, RegistryMeta};
    use chrono::DateTime;

    fn agent(zns: &str) -> AgentRecord {
        AgentRecord {
            agent_id: derive_agent_id(zns),
            zns_id: zns.to_string(),
            name: zns.to_string(),
            created_at: DateTime::from_timestamp(1, 0).unwrap(),
            position: 0,
            definition: None,
            parent: None,
            project_id: None,
            folder: None,
            archived: false,
            removed: false,
            title: None,
            code: None,
            subtitle: None,
            archived_at: None,
            spawned_by: None,
            plan_limit_fallback: None,
        }
    }

    #[test]
    fn each_row_is_keyed_by_its_id_and_holds_its_json() {
        let snapshot = RegistrySnapshot {
            agents: vec![agent("a"), agent("b")],
            projects: vec![ProjectRecord {
                id: "p1".to_string(),
                folder: "/work/p1".into(),
                created_at: DateTime::from_timestamp(2, 0).unwrap(),
                position: 0,
                removed: false,
            }],
            meta: Some(RegistryMeta::default()),
        };
        let rows = rows_of(&snapshot).unwrap();
        let tables: Vec<Table> = rows.iter().map(|row| row.table).collect();
        assert_eq!(
            tables,
            [
                AGENTS,
                AGENTS,
                PROJECTS,
                REGISTRY_META
            ]
        );
        assert_eq!(rows[0].key, derive_agent_id("a").as_bytes());
        let back: AgentRecord = serde_json::from_slice(&rows[1].plain).unwrap();
        assert_eq!(back, snapshot.agents[1]);
        assert_eq!(rows[2].key, b"p1");
        assert_eq!(rows[3].key, META_KEY);
    }

    #[test]
    fn no_settings_no_settings_row() {
        let rows = rows_of(&RegistrySnapshot::default()).unwrap();
        assert!(rows.is_empty());
    }
}
