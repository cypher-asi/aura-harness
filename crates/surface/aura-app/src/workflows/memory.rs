//! [`MemoryWorkflows`]: workflows kept in memory for the session, until
//! the Workflows core keeps them.

use super::{WorkflowsApi, WorkflowsError};
use async_trait::async_trait;
use aura_ui::events::WorkflowView;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Workflows for this session only; none of them can run.
#[derive(Debug, Default)]
pub struct MemoryWorkflows {
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    rows: Vec<WorkflowView>,
    /// The number the next id takes
    next: u64,
}

impl Inner {
    fn new_id(&mut self) -> String {
        self.next += 1;
        format!("wf-{}", self.next)
    }

    fn find(&mut self, id: &str) -> Result<&mut WorkflowView, WorkflowsError> {
        self.rows
            .iter_mut()
            .find(|row| row.id == id)
            .ok_or_else(|| WorkflowsError::NotFound { id: id.to_string() })
    }
}

/// `name` trimmed, or why it can't be one.
fn name_of(name: &str) -> Result<String, WorkflowsError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(WorkflowsError::EmptyName);
    }
    Ok(name.to_string())
}

impl MemoryWorkflows {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl WorkflowsApi for MemoryWorkflows {
    async fn list(&self) -> Vec<WorkflowView> {
        self.lock().rows.clone()
    }

    async fn create(&self, name: &str) -> Result<String, WorkflowsError> {
        let name = name_of(name)?;
        let mut inner = self.lock();
        let id = inner.new_id();
        inner.rows.push(WorkflowView {
            id: id.clone(),
            name,
            ..WorkflowView::default()
        });
        Ok(id)
    }

    async fn rename(&self, id: &str, name: &str) -> Result<(), WorkflowsError> {
        let name = name_of(name)?;
        self.lock().find(id)?.name = name;
        Ok(())
    }

    async fn duplicate(&self, id: &str) -> Result<String, WorkflowsError> {
        let mut inner = self.lock();
        let source = inner.find(id)?.clone();
        let copy_id = inner.new_id();
        let at = inner
            .rows
            .iter()
            .position(|row| row.id == id)
            .map_or(0, |at| at + 1);
        // A copy starts off: it should not fire twice for one ignition.
        inner.rows.insert(
            at,
            WorkflowView {
                id: copy_id.clone(),
                name: format!("{} copy", source.name),
                enabled: false,
                running: false,
                last_run: None,
                next_run_ms: None,
                ..source
            },
        );
        Ok(copy_id)
    }

    async fn delete(&self, id: &str) -> Result<(), WorkflowsError> {
        let mut inner = self.lock();
        let before = inner.rows.len();
        inner.rows.retain(|row| row.id != id);
        if inner.rows.len() == before {
            return Err(WorkflowsError::NotFound { id: id.to_string() });
        }
        Ok(())
    }

    async fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), WorkflowsError> {
        self.lock().find(id)?.enabled = enabled;
        Ok(())
    }

    async fn run_now(&self, id: &str) -> Result<String, WorkflowsError> {
        self.lock().find(id)?;
        Err(WorkflowsError::Unavailable(
            "Workflows can't run yet: the workflow engine hasn't landed".to_string(),
        ))
    }
}
