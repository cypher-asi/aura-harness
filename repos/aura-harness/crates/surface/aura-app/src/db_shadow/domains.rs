//! The stores the sync copies besides the record, in section 7.1's order
//! (`docs/postgres-migration.md`, phase 5).

use aura_store_db::RocksStore;
use aura_store_shadow::{
    Domain, Families, Files, GateLearning, MergeQueues, Registry, Tree, DATA_DIR_GROUPS, GROUPS,
    TREE_GROUPS,
};
use std::path::Path;
use std::sync::Arc;

/// Where the stores are.
pub(crate) struct Stores<'a> {
    pub store: &'a Arc<RocksStore>,
    /// The store's data dir, where the hub's JSON files are
    pub data_dir: &'a Path,
    /// The store is opened as a RocksDB secondary (`aura db verify`)
    pub secondary: bool,
}

/// Every store copied besides the record, in order.
pub(crate) fn domains(at: &Stores<'_>) -> Vec<Arc<dyn Domain>> {
    let registry = if at.secondary {
        Registry::secondary(Arc::clone(at.store))
    } else {
        Registry::new(Arc::clone(at.store))
    };
    let mut domains: Vec<Arc<dyn Domain>> = vec![Arc::new(registry)];
    for &group in GROUPS {
        domains.push(Arc::new(Families::new(Arc::clone(at.store), group)));
    }
    for &group in DATA_DIR_GROUPS {
        domains.push(Arc::new(Files::new(at.data_dir.to_path_buf(), group)));
    }
    for &group in TREE_GROUPS {
        domains.push(Arc::new(Tree::new(at.data_dir.to_path_buf(), group)));
    }
    domains.push(Arc::new(GateLearning::in_data_dir(at.data_dir)));
    domains.push(Arc::new(MergeQueues::new(
        Arc::clone(at.store),
        at.secondary,
    )));
    domains
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_store_is_listed_once_with_the_registry_first() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(RocksStore::open(dir.path().join("db"), false).unwrap());
        let found = domains(&Stores {
            store: &store,
            data_dir: dir.path(),
            secondary: false,
        });
        let names: Vec<&str> = found.iter().map(|domain| domain.name()).collect();
        assert_eq!(names.first(), Some(&"registry"));
        assert_eq!(
            names.len(),
            3 + GROUPS.len() + DATA_DIR_GROUPS.len() + TREE_GROUPS.len()
        );
        let unique: HashSet<&str> = names.iter().copied().collect();
        assert_eq!(unique.len(), names.len(), "{names:?}");
    }
}
