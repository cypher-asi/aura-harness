//! A one-shot dispatch table for the authenticated headless kernel. It is
//! never stored in the registry, checkpointed, or looked up by ancestor.

use super::HeadlessOptions;
use anyhow::{ensure, Context};
use aura_core_modes::AgentMode;
use aura_core_types::AgentId;
use aura_exec_tools::{Tool, ToolConfig};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub(crate) struct ScopedTools {
    owner: AgentId,
    workspace: PathBuf,
    tools: Mutex<Option<Vec<Box<dyn Tool>>>>,
}

impl ScopedTools {
    pub(super) fn bind(
        registry: &mut crate::agent_registry::AgentRegistry,
        workspace: &Path,
        handlers: Option<Vec<Box<dyn Tool>>>,
        definitions: &mut Vec<aura_model::ToolDefinition>,
        filter: &mut super::ToolFilter,
    ) -> anyhow::Result<Option<Self>> {
        let Some(mut handlers) = handlers else {
            super::warn_unknown_tools(filter, definitions);
            return Ok(None);
        };
        let owner = registry.headless()?.agent_id();
        let folder = registry
            .project_folder(owner)
            .context("missing headless project folder")?;
        ensure!(
            folder.canonicalize()? == workspace,
            "XYOLO workspace changed"
        );
        *definitions = handlers.iter().map(|tool| tool.definition()).collect();
        super::warn_unknown_tools(filter, definitions);
        filter.restrict_to(definitions);
        handlers.retain(|tool| filter.permits(tool.name()));
        definitions.retain(|tool| filter.permits(&tool.name));
        Ok(Some(Self {
            owner,
            workspace: workspace.to_path_buf(),
            tools: Mutex::new(Some(handlers)),
        }))
    }

    pub(crate) fn take(
        &self,
        agent: AgentId,
        parents: &[AgentId],
        workspace: &Path,
    ) -> anyhow::Result<Vec<Box<dyn Tool>>> {
        ensure!(
            agent == self.owner && parents.is_empty(),
            "XYOLO is bound to the headless agent only"
        );
        ensure!(
            workspace.canonicalize()? == self.workspace,
            "XYOLO workspace changed"
        );
        self.tools
            .lock()
            .map_err(|_| anyhow::anyhow!("XYOLO scope unavailable"))?
            .take()
            .context("XYOLO session already opened")
    }
}

pub(super) async fn authorize(
    args: &HeadlessOptions,
    mode: AgentMode,
    workspace: &Path,
    config: &ToolConfig,
) -> anyhow::Result<Option<Vec<Box<dyn Tool>>>> {
    let Some(root) = &args.xyolo_root else {
        return Ok(None);
    };
    ensure!(
        args.resume.is_none() && !args.continue_session,
        "XYOLO requires a fresh session"
    );
    ensure!(mode == AgentMode::Agent, "XYOLO requires agent mode");
    ensure!(
        workspace.parent().is_some()
            && workspace.is_absolute()
            && workspace.is_dir()
            && !workspace.starts_with(root)
            && !root.starts_with(workspace),
        "XYOLO requires disjoint, bounded roots"
    );
    ensure!(
        config.extra_allowed_paths.is_empty() && !config.command.bypass_allowlists,
        "XYOLO cannot use an expanded sandbox"
    );
    let exchange = root.clone();
    let workspace = workspace.to_path_buf();
    let grant = tokio::task::spawn_blocking(move || {
        aura_exec_tools::xyolo_authorize(&exchange, &workspace)
    })
    .await
    .context("joining XYOLO authorization")?
    .context("authorizing private XYOLO root")?;
    eprintln!(
        "Authorized XYOLO exchange for this session: {}",
        root.display()
    );
    Ok(Some(grant.into_isolated_tools()))
}
