//! The workflows the WORKFLOWS app lists, and what its actions do.
//!
//! The app talks to a [`WorkflowsApi`]. Until the Workflows core lands it
//! is [`MemoryWorkflows`]: workflows last for the session only, and
//! "run now" says they can't run yet. Switching to the core is
//! [`open`]'s one constructor.
//!
//! Each action runs off the event loop ([`act`]); what it said goes back
//! as `UiCommand::WorkflowNotice`, then the whole list as
//! `UiCommand::SetWorkflows`.

mod memory;
#[cfg(test)]
mod tests;

pub use memory::MemoryWorkflows;

use async_trait::async_trait;
use aura_ui::events::{WorkflowAction, WorkflowView};
use aura_ui::UiCommand;
use std::sync::{Arc, OnceLock};
use tokio::sync::mpsc;
use tracing::info;

/// Why a workflow action did not happen.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum WorkflowsError {
    #[error("no workflow {id}")]
    NotFound { id: String },
    #[error("a workflow needs a name")]
    EmptyName,
    #[error("{0}")]
    Unavailable(String),
}

/// What the WORKFLOWS app asks of the workflows.
#[async_trait]
pub trait WorkflowsApi: Send + Sync {
    /// Every workflow, in the list's order.
    async fn list(&self) -> Vec<WorkflowView>;
    /// Make a workflow called `name`; its id.
    async fn create(&self, name: &str) -> Result<String, WorkflowsError>;
    async fn rename(&self, id: &str, name: &str) -> Result<(), WorkflowsError>;
    /// Make a copy of `id`; the copy's id.
    async fn duplicate(&self, id: &str) -> Result<String, WorkflowsError>;
    async fn delete(&self, id: &str) -> Result<(), WorkflowsError>;
    async fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), WorkflowsError>;
    /// Start a run of `id` now; what to tell the user.
    async fn run_now(&self, id: &str) -> Result<String, WorkflowsError>;
}

/// The process's workflows, once opened.
static SERVICE: OnceLock<Arc<dyn WorkflowsApi>> = OnceLock::new();

/// Open this process's workflows, once; later calls return the first.
pub fn open() -> Arc<dyn WorkflowsApi> {
    Arc::clone(SERVICE.get_or_init(|| Arc::new(MemoryWorkflows::default())))
}

/// Run `action` on workflow `id` off the event loop, then send what it
/// said and the whole list back. Does nothing before [`open`].
pub(crate) fn act(commands: mpsc::Sender<UiCommand>, id: String, action: WorkflowAction) {
    let Some(api) = SERVICE.get().map(Arc::clone) else {
        return;
    };
    tokio::spawn(async move { run_and_send(api.as_ref(), &commands, &id, action).await });
}

/// [`act`]'s work, for tests: run, say, send the list. A closed UI takes
/// nothing more, so send failures are left be.
pub(crate) async fn run_and_send(
    api: &dyn WorkflowsApi,
    commands: &mpsc::Sender<UiCommand>,
    id: &str,
    action: WorkflowAction,
) {
    if let Some((ok, text)) = run(api, id, action).await {
        info!(workflow = %id, ok, "Workflow action done");
        let said = if ok { Ok(text) } else { Err(text) };
        let _ = commands.send(UiCommand::WorkflowNotice(said)).await;
    }
    let _ = commands
        .send(UiCommand::SetWorkflows(api.list().await))
        .await;
}

/// Run `action` on `id`: whether it worked and what to say; `None` for a
/// refresh.
async fn run(api: &dyn WorkflowsApi, id: &str, action: WorkflowAction) -> Option<(bool, String)> {
    let said = match action {
        WorkflowAction::Refresh => return None,
        WorkflowAction::Create { name } => api
            .create(&name)
            .await
            .map(|_| format!("Workflow \"{}\" made", name.trim())),
        WorkflowAction::Rename { name } => api
            .rename(id, &name)
            .await
            .map(|()| format!("Renamed to \"{}\"", name.trim())),
        WorkflowAction::Duplicate => api.duplicate(id).await.map(|_| "Duplicated".to_string()),
        WorkflowAction::Delete => api.delete(id).await.map(|()| "Deleted".to_string()),
        WorkflowAction::SetEnabled { enabled } => api
            .set_enabled(id, enabled)
            .await
            .map(|()| if enabled { "Enabled" } else { "Disabled" }.to_string()),
        WorkflowAction::RunNow => api.run_now(id).await,
    };
    Some(match said {
        Ok(text) => (true, text),
        Err(error) => (false, error.to_string()),
    })
}
