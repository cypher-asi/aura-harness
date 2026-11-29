//! Workflow definitions: create, read, save, rename, enable, delete and
//! their schedule state.

use super::keys;
use super::{SaveError, WorkflowStoreError};
use crate::cf;
use crate::seal::SealCipher;
use aura_core_workflows::{Graph, Workflow, WorkflowId, WorkflowVersion};
use rocksdb::{
    BoundColumnFamily, DBWithThreadMode, Direction, IteratorMode, MultiThreaded, WriteBatch,
    WriteOptions,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

type Db = DBWithThreadMode<MultiThreaded>;
type Result<T> = std::result::Result<T, WorkflowStoreError>;
/// A raw `(key, value)` row.
pub(super) type Row = (Box<[u8]>, Box<[u8]>);

/// Runs kept per workflow.
pub const MAX_RUNS_KEPT: usize = 200;

/// When a workflow's schedule fired last and fires next.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleState {
    #[serde(default)]
    pub last_fired_ms: Option<u64>,
    #[serde(default)]
    pub next_fire_ms: Option<u64>,
}

/// Workflows and their runs.
#[derive(Clone)]
pub struct WorkflowStore {
    pub(super) db: Arc<Db>,
    cipher: Option<Arc<SealCipher>>,
    sync_writes: bool,
    /// Serializes read-check-write changes across clones.
    pub(super) write_lock: Arc<Mutex<()>>,
}

impl std::fmt::Debug for WorkflowStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkflowStore")
            .field("sealed", &self.cipher.is_some())
            .finish_non_exhaustive()
    }
}

/// Lock `mutex`, recovering from poisoning: it guards `()`.
pub(super) fn lock(mutex: &Mutex<()>) -> MutexGuard<'_, ()> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl WorkflowStore {
    /// The workflows of `store`, sealed when it is.
    #[must_use]
    pub fn for_store(store: &crate::RocksStore) -> Self {
        Self {
            db: Arc::clone(store.db_handle()),
            cipher: store.cipher().cloned(),
            sync_writes: store.sync_writes(),
            write_lock: Arc::new(Mutex::new(())),
        }
    }

    /// Store `workflow`, new, at its version.
    ///
    /// # Errors
    /// Sealing, encoding and store failures.
    pub fn create(&self, workflow: &Workflow) -> Result<()> {
        let _guard = lock(&self.write_lock);
        let mut batch = WriteBatch::default();
        self.stage_workflow(&mut batch, workflow)?;
        self.commit(batch, "a new workflow")
    }

    /// The workflow `id`, if there is one.
    ///
    /// # Errors
    /// Unsealing, decoding and store failures.
    pub fn get(&self, id: &WorkflowId) -> Result<Option<Workflow>> {
        self.read(cf::WORKFLOWS, &keys::workflow(id), "a workflow")
    }

    /// The workflow `id` at `version`, as a run ran it.
    ///
    /// # Errors
    /// Unsealing, decoding and store failures.
    pub fn at_version(
        &self,
        id: &WorkflowId,
        version: WorkflowVersion,
    ) -> Result<Option<Workflow>> {
        self.read(
            cf::WORKFLOWS,
            &keys::version(id, version),
            "a workflow version",
        )
    }

    /// Every workflow, by name.
    ///
    /// # Errors
    /// Unsealing, decoding and store failures.
    pub fn list(&self) -> Result<Vec<Workflow>> {
        let rows = self.scan(cf::WORKFLOWS, keys::WORKFLOW_PREFIX, keys::WORKFLOW_PREFIX)?;
        let mut workflows = rows
            .iter()
            .map(|(_, value)| self.decode::<Workflow>(value, "a workflow"))
            .collect::<Result<Vec<_>>>()?;
        workflows.sort_by_key(|workflow| workflow.name.to_lowercase());
        Ok(workflows)
    }

    /// Store `graph` as the next version of `id`, if it is still at
    /// `base`; returns the workflow saved.
    ///
    /// # Errors
    /// [`SaveError::Stale`] when it moved on, [`SaveError::Missing`] when
    /// there is none, and store failures.
    pub fn save_graph(
        &self,
        id: &WorkflowId,
        base: WorkflowVersion,
        graph: Graph,
        now_ms: u64,
    ) -> std::result::Result<Workflow, SaveError> {
        self.change(id, Some(base), now_ms, |workflow| workflow.graph = graph)
    }

    /// Change `id`'s name, its description when `description` is `Some`,
    /// or whether it is enabled, through `edit`, as a new version.
    ///
    /// # Errors
    /// [`SaveError::Missing`] and store failures.
    pub fn edit(
        &self,
        id: &WorkflowId,
        now_ms: u64,
        edit: impl FnOnce(&mut Workflow),
    ) -> std::result::Result<Workflow, SaveError> {
        self.change(id, None, now_ms, edit)
    }

    fn change(
        &self,
        id: &WorkflowId,
        base: Option<WorkflowVersion>,
        now_ms: u64,
        edit: impl FnOnce(&mut Workflow),
    ) -> std::result::Result<Workflow, SaveError> {
        let _guard = lock(&self.write_lock);
        let mut workflow = self.get(id)?.ok_or(SaveError::Missing)?;
        if base.is_some_and(|base| base != workflow.version) {
            return Err(SaveError::Stale {
                current: workflow.version,
            });
        }
        edit(&mut workflow);
        workflow.version = workflow.version.next();
        workflow.updated_at_ms = now_ms;
        let mut batch = WriteBatch::default();
        self.stage_workflow(&mut batch, &workflow)?;
        self.commit(batch, "a workflow")?;
        Ok(workflow)
    }

    /// Delete `id` and its schedule; its versions and runs stay, so its
    /// history still shows. Returns whether there was one.
    ///
    /// # Errors
    /// Store failures.
    pub fn delete(&self, id: &WorkflowId) -> Result<bool> {
        let _guard = lock(&self.write_lock);
        if self.get(id)?.is_none() {
            return Ok(false);
        }
        let family = self.cf(cf::WORKFLOWS)?;
        let mut batch = WriteBatch::default();
        batch.delete_cf(&family, keys::workflow(id));
        batch.delete_cf(&family, keys::schedule(id));
        self.commit(batch, "deleting a workflow")?;
        Ok(true)
    }

    /// The schedule state of `id`.
    ///
    /// # Errors
    /// Unsealing, decoding and store failures.
    pub fn schedule(&self, id: &WorkflowId) -> Result<ScheduleState> {
        Ok(self
            .read(cf::WORKFLOWS, &keys::schedule(id), "a schedule")?
            .unwrap_or_default())
    }

    /// Store the schedule state of `id`.
    ///
    /// # Errors
    /// Sealing, encoding and store failures.
    pub fn set_schedule(&self, id: &WorkflowId, state: ScheduleState) -> Result<()> {
        let mut batch = WriteBatch::default();
        let value = self.encode(&state, "a schedule")?;
        batch.put_cf(&self.cf(cf::WORKFLOWS)?, keys::schedule(id), value);
        self.commit(batch, "a schedule")
    }

    fn stage_workflow(&self, batch: &mut WriteBatch, workflow: &Workflow) -> Result<()> {
        let family = self.cf(cf::WORKFLOWS)?;
        let value = self.encode(workflow, "a workflow")?;
        batch.put_cf(&family, keys::workflow(&workflow.id), &value);
        batch.put_cf(
            &family,
            keys::version(&workflow.id, workflow.version),
            value,
        );
        Ok(())
    }
}

/// Raw row access.
impl WorkflowStore {
    pub(super) fn cf(&self, name: &'static str) -> Result<Arc<BoundColumnFamily<'_>>> {
        self.db
            .cf_handle(name)
            .ok_or(WorkflowStoreError::MissingColumnFamily(name))
    }

    pub(super) fn encode<T: Serialize>(&self, value: &T, what: &str) -> Result<Vec<u8>> {
        let plain = serde_json::to_vec(value).map_err(|source| WorkflowStoreError::Serde {
            context: format!("encoding {what}"),
            source,
        })?;
        match &self.cipher {
            Some(cipher) => cipher
                .seal(&plain)
                .map_err(|source| WorkflowStoreError::Seal {
                    context: format!("sealing {what}"),
                    source,
                }),
            None => Ok(plain),
        }
    }

    pub(super) fn decode<T: DeserializeOwned>(&self, bytes: &[u8], what: &str) -> Result<T> {
        let plain = match &self.cipher {
            Some(cipher) => {
                Cow::Owned(
                    cipher
                        .open(bytes)
                        .map_err(|source| WorkflowStoreError::Seal {
                            context: format!("opening {what}"),
                            source,
                        })?,
                )
            }
            None => Cow::Borrowed(bytes),
        };
        serde_json::from_slice(&plain).map_err(|source| WorkflowStoreError::Serde {
            context: format!("decoding {what}"),
            source,
        })
    }

    pub(super) fn read<T: DeserializeOwned>(
        &self,
        family: &'static str,
        key: &[u8],
        what: &str,
    ) -> Result<Option<T>> {
        let bytes =
            self.db
                .get_cf(&self.cf(family)?, key)
                .map_err(|source| WorkflowStoreError::Rocks {
                    context: format!("reading {what}"),
                    source,
                })?;
        bytes.map(|bytes| self.decode(&bytes, what)).transpose()
    }

    /// Every row of `family` whose key starts with `prefix`, from `start`.
    pub(super) fn scan(
        &self,
        family: &'static str,
        prefix: &[u8],
        start: &[u8],
    ) -> Result<Vec<Row>> {
        let family_handle = self.cf(family)?;
        let mut rows = Vec::new();
        let mode = IteratorMode::From(start, Direction::Forward);
        for item in self.db.iterator_cf(&family_handle, mode) {
            let (key, value) = item.map_err(|source| WorkflowStoreError::Rocks {
                context: format!("scanning {family}"),
                source,
            })?;
            if !key.starts_with(prefix) {
                break;
            }
            rows.push((key, value));
        }
        Ok(rows)
    }

    pub(super) fn commit(&self, batch: WriteBatch, what: &str) -> Result<()> {
        let mut opts = WriteOptions::default();
        opts.set_sync(self.sync_writes);
        self.db
            .write_opt(batch, &opts)
            .map_err(|source| WorkflowStoreError::Rocks {
                context: format!("writing {what}"),
                source,
            })
    }
}
