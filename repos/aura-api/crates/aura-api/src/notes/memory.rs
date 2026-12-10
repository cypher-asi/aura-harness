//! [`MemoryNotes`]: notes in memory, for tests that run without
//! Postgres. Scoped by org and user as the database scopes them, and
//! deciding commits with aura-db's own [`aura_db::decide_commit`].

use super::{LibraryName, Notes, Remover, Sha256, SWEEP_LIMIT};
use crate::error::ApiError;
use async_trait::async_trait;
use aura_db::{
    decide_commit, DbError, Decision, NoteChange, NoteCommit, NoteFile, NoteLibrary, NotePage,
    Tenant, Uuid,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// One library: its commit number and files.
#[derive(Clone)]
struct Library {
    library: NoteLibrary,
    seq: i64,
    files: BTreeMap<String, NoteFile>,
}

/// One object: its size, whether it is stored, and when it was touched.
struct Object {
    size: u64,
    stored: bool,
    touched: Instant,
}

/// One user's notes.
#[derive(Default)]
struct Space {
    libraries: BTreeMap<Uuid, Library>,
    objects: BTreeMap<String, Object>,
}

/// [`Notes`] in memory.
#[doc(hidden)]
#[derive(Default)]
pub struct MemoryNotes {
    spaces: Mutex<HashMap<(Uuid, Uuid), Space>>,
    /// When set, every sweep uses this grace instead of the one asked for,
    /// so a test can sweep at once.
    pub sweep_grace: Option<Duration>,
}

impl MemoryNotes {
    /// Notes whose sweeps use `grace` whatever they are asked.
    #[must_use]
    pub fn with_sweep_grace(grace: Duration) -> Self {
        Self {
            sweep_grace: Some(grace),
            ..Self::default()
        }
    }

    fn spaces(&self) -> MutexGuard<'_, HashMap<(Uuid, Uuid), Space>> {
        // A test that panicked while holding the lock left whole values.
        self.spaces.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn with<T>(&self, tenant: Tenant, f: impl FnOnce(&mut Space) -> T) -> T {
        let mut spaces = self.spaces();
        f(spaces.entry((tenant.org_id, tenant.user_id)).or_default())
    }
}

#[async_trait]
impl Notes for MemoryNotes {
    async fn libraries(&self, tenant: Tenant) -> Result<Vec<NoteLibrary>, DbError> {
        let mut all: Vec<NoteLibrary> = self.with(tenant, |space| {
            space
                .libraries
                .values()
                .map(|l| l.library.clone())
                .collect()
        });
        all.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(all)
    }

    async fn ensure_library(
        &self,
        tenant: Tenant,
        name: &LibraryName,
    ) -> Result<(NoteLibrary, bool), DbError> {
        Ok(self.with(tenant, |space| {
            if let Some(found) = space
                .libraries
                .values()
                .find(|l| l.library.name == name.as_str())
            {
                return (found.library.clone(), false);
            }
            let library = NoteLibrary {
                library_id: Uuid::now_v7(),
                name: name.as_str().to_string(),
                created_at_ms: 1,
            };
            let made = Library {
                library: library.clone(),
                seq: 0,
                files: BTreeMap::new(),
            };
            space.libraries.insert(library.library_id, made);
            (library, true)
        }))
    }

    async fn changes(
        &self,
        tenant: Tenant,
        library: Uuid,
        since: i64,
        limit: usize,
    ) -> Result<Option<NotePage>, DbError> {
        Ok(self.with(tenant, |space| {
            let library = space.libraries.get(&library)?;
            let mut files: Vec<NoteFile> = library
                .files
                .values()
                .filter(|f| f.seq > since)
                .cloned()
                .collect();
            files.sort_by_key(|f| f.seq);
            let more = files.len() > limit;
            files.truncate(limit);
            Some(NotePage { files, more })
        }))
    }

    async fn commit(
        &self,
        tenant: Tenant,
        library: Uuid,
        changes: &[NoteChange],
    ) -> Result<Option<Vec<NoteCommit>>, DbError> {
        Ok(self.with(tenant, |space| {
            let mut copy = space.libraries.get(&library)?.clone();
            let results = changes
                .iter()
                .map(|change| apply(&mut copy, &space.objects, change))
                .collect();
            space.libraries.insert(library, copy);
            Some(results)
        }))
    }

    async fn stored(&self, tenant: Tenant, hashes: &[String]) -> Result<Vec<String>, DbError> {
        Ok(self.with(tenant, |space| {
            hashes
                .iter()
                .filter(|h| space.objects.get(*h).is_some_and(|o| o.stored))
                .cloned()
                .collect()
        }))
    }

    async fn touch(&self, tenant: Tenant, sha256: &Sha256, size: u64) -> Result<bool, DbError> {
        Ok(self.with(tenant, |space| {
            let object = space
                .objects
                .entry(sha256.as_str().to_string())
                .or_insert(Object {
                    size,
                    stored: false,
                    touched: Instant::now(),
                });
            object.touched = Instant::now();
            object.stored
        }))
    }

    async fn mark_stored(&self, tenant: Tenant, sha256: &Sha256) -> Result<(), DbError> {
        self.with(tenant, |space| {
            if let Some(object) = space.objects.get_mut(sha256.as_str()) {
                object.stored = true;
                object.touched = Instant::now();
            }
        });
        Ok(())
    }

    async fn bytes_used(&self, tenant: Tenant) -> Result<u64, DbError> {
        Ok(self.with(tenant, |space| {
            space
                .objects
                .values()
                .filter(|o| o.stored)
                .map(|o| o.size)
                .sum()
        }))
    }

    async fn sweep(
        &self,
        tenant: Tenant,
        grace: Duration,
        remover: &dyn Remover,
    ) -> Result<usize, ApiError> {
        let grace = self.sweep_grace.unwrap_or(grace);
        let unused: Vec<String> = self.with(tenant, |space| {
            let named = |hash: &str| {
                space
                    .libraries
                    .values()
                    .flat_map(|l| l.files.values())
                    .any(|f| f.sha256.as_deref() == Some(hash))
            };
            space
                .objects
                .iter()
                .filter(|(hash, o)| o.touched.elapsed() >= grace && !named(hash))
                .map(|(hash, _)| hash.clone())
                .take(SWEEP_LIMIT)
                .collect()
        });
        if unused.is_empty() {
            return Ok(0);
        }
        if let Err(error) = remover.remove(&unused).await {
            self.with(tenant, |space| {
                for hash in &unused {
                    if let Some(object) = space.objects.get_mut(hash) {
                        object.stored = false;
                    }
                }
            });
            return Err(error.into());
        }
        self.with(tenant, |space| {
            for hash in &unused {
                space.objects.remove(hash);
            }
        });
        Ok(unused.len())
    }
}

/// Apply `change` to `library` as aura-db's commit does.
fn apply(
    library: &mut Library,
    objects: &BTreeMap<String, Object>,
    change: &NoteChange,
) -> NoteCommit {
    let size = change
        .sha256
        .as_ref()
        .and_then(|h| objects.get(h))
        .filter(|o| o.stored)
        .map(|o| i64::try_from(o.size).unwrap_or(i64::MAX));
    let path = change.path.clone();
    match decide_commit(library.files.get(&path), change, size.is_some()) {
        Decision::Write { version } => {
            library.seq += 1;
            let file = NoteFile {
                path: path.clone(),
                sha256: change.sha256.clone(),
                size: size.unwrap_or(0),
                version,
                seq: library.seq,
                updated_at_ms: 1,
            };
            library.files.insert(path.clone(), file);
            NoteCommit::Committed {
                path,
                version,
                seq: library.seq,
            }
        }
        Decision::Nothing => NoteCommit::Committed {
            path,
            version: 0,
            seq: 0,
        },
        Decision::Conflict => NoteCommit::Conflict {
            current: library.files.get(&path).cloned(),
            path,
        },
        Decision::MissingObject => NoteCommit::MissingObject { path },
    }
}
