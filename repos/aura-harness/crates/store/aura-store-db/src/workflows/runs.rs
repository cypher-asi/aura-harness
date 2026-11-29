//! Runs: their events, the summary each folds to, history and pruning.

use super::keys;
use super::store::{lock, WorkflowStore, MAX_RUNS_KEPT};
use super::WorkflowStoreError;
use crate::cf;
use aura_core_workflows::{fold, RunEvent, RunId, RunLog, RunStatus, RunSummary, WorkflowId};
use rocksdb::{Direction, IteratorMode, WriteBatch};

type Result<T> = std::result::Result<T, WorkflowStoreError>;

impl WorkflowStore {
    /// Store the events of a run past the first `stored`, and the summary
    /// all of `events` fold to, in one batch. With `stored == 0` this
    /// starts the run, and prunes its workflow's oldest runs past
    /// [`MAX_RUNS_KEPT`]. Returns the run's log.
    ///
    /// # Errors
    /// [`WorkflowStoreError::NoStart`] when `events` don't start the run;
    /// sealing, encoding and store failures.
    pub fn record(&self, events: &[RunEvent], stored: usize) -> Result<RunLog> {
        let log = fold(events).ok_or_else(|| WorkflowStoreError::NoStart(String::new()))?;
        let run = &log.run;
        let _guard = lock(&self.write_lock);
        let mut batch = WriteBatch::default();
        let event_cf = self.cf(cf::WORKFLOW_RUN_EVENTS)?;
        for (seq, event) in events.iter().enumerate().skip(stored) {
            let value = self.encode(event, "a run event")?;
            batch.put_cf(&event_cf, keys::event(&run.run_id, seq as u64), value);
        }
        let run_key = keys::run(&run.workflow_id, run.started_at_ms, &run.run_id);
        let runs_cf = self.cf(cf::WORKFLOW_RUNS)?;
        batch.put_cf(&runs_cf, &run_key, self.encode(run, "a run")?);
        if stored == 0 {
            batch.put_cf(
                &runs_cf,
                keys::run_index(&run.run_id),
                self.encode(&run_key, "a run key")?,
            );
            self.stage_prune(&mut batch, &run.workflow_id)?;
        }
        self.commit(batch, "a run")?;
        Ok(log)
    }

    /// Up to `limit` runs of `id` started before `before_ms` (all when
    /// `None`), newest first.
    ///
    /// # Errors
    /// Unsealing, decoding and store failures.
    pub fn runs(
        &self,
        id: &WorkflowId,
        before_ms: Option<u64>,
        limit: usize,
    ) -> Result<Vec<RunSummary>> {
        let prefix = keys::runs_of(id);
        let start = match before_ms {
            Some(before) => keys::runs_before(id, before),
            None => [prefix.as_slice(), b"~"].concat(),
        };
        let family = self.cf(cf::WORKFLOW_RUNS)?;
        let mut runs = Vec::new();
        for item in self
            .db
            .iterator_cf(&family, IteratorMode::From(&start, Direction::Reverse))
        {
            let (key, value) = item.map_err(|source| WorkflowStoreError::Rocks {
                context: "scanning runs".to_string(),
                source,
            })?;
            if !key.starts_with(&prefix) || runs.len() >= limit {
                break;
            }
            // Reverse from `start` lands on the last key at or below it, so
            // a run started at `before_ms` itself (a longer key) is left out.
            runs.push(self.decode(&value, "a run")?);
        }
        Ok(runs)
    }

    /// The log of `run_id`, replayed from its events.
    ///
    /// # Errors
    /// Unsealing, decoding and store failures.
    pub fn run_log(&self, run_id: &RunId) -> Result<Option<RunLog>> {
        Ok(fold(&self.events(run_id)?))
    }

    /// The events of `run_id`, in order.
    ///
    /// # Errors
    /// Unsealing, decoding and store failures.
    pub fn events(&self, run_id: &RunId) -> Result<Vec<RunEvent>> {
        let prefix = keys::events_of(run_id);
        self.scan(cf::WORKFLOW_RUN_EVENTS, &prefix, &prefix)?
            .iter()
            .map(|(_, value)| self.decode(value, "a run event"))
            .collect()
    }

    /// Every run still marked running: left so when the app stopped.
    ///
    /// # Errors
    /// Unsealing, decoding and store failures.
    pub fn running(&self) -> Result<Vec<RunSummary>> {
        let rows = self.scan(cf::WORKFLOW_RUNS, keys::RUN_PREFIX, keys::RUN_PREFIX)?;
        let mut running = Vec::new();
        for (_, value) in &rows {
            let run: RunSummary = self.decode(value, "a run")?;
            if run.status == RunStatus::Running {
                running.push(run);
            }
        }
        Ok(running)
    }

    /// Stage deleting the oldest runs of `id` so that, with the one being
    /// started, at most [`MAX_RUNS_KEPT`] are kept.
    fn stage_prune(&self, batch: &mut WriteBatch, id: &WorkflowId) -> Result<()> {
        let prefix = keys::runs_of(id);
        let rows = self.scan(cf::WORKFLOW_RUNS, &prefix, &prefix)?;
        let excess = (rows.len() + 1).saturating_sub(MAX_RUNS_KEPT);
        let runs_cf = self.cf(cf::WORKFLOW_RUNS)?;
        let event_cf = self.cf(cf::WORKFLOW_RUN_EVENTS)?;
        for (key, value) in rows.iter().take(excess) {
            let run: RunSummary = self.decode(value, "a run")?;
            batch.delete_cf(&runs_cf, key);
            batch.delete_cf(&runs_cf, keys::run_index(&run.run_id));
            let events = keys::events_of(&run.run_id);
            for (event_key, _) in self.scan(cf::WORKFLOW_RUN_EVENTS, &events, &events)? {
                batch.delete_cf(&event_cf, event_key);
            }
        }
        Ok(())
    }
}
