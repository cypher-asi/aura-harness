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
    pub(super) fn bind(owner: AgentId, workspace: PathBuf, tools: Vec<Box<dyn Tool>>) -> Self {
        Self {
            owner,
            workspace,
            tools: Mutex::new(Some(tools)),
        }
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

pub(super) fn authorize(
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
    let grant = aura_exec_tools::xyolo_authorize(root, workspace)
        .context("authorizing private XYOLO root")?;
    eprintln!(
        "Authorized XYOLO exchange for this session: {}",
        root.display()
    );
    Ok(Some(grant.into_isolated_tools()))
}
