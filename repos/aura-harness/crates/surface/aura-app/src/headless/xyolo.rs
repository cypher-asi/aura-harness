//! Ephemeral `-p` profile. There is deliberately no hub, kernel factory,
//! registry, session checkpoint, command scratch, or general executor here.

use super::{choose_model, read_prompt, HeadlessOptions, OutputFormat};
use anyhow::{ensure, Context};
use aura_agent::{AgentLoop, AgentToolExecutor, ToolCallInfo, ToolCallResult};
use aura_core_modes::AgentMode;
use aura_exec_tools::{xyolo_authorize, Sandbox, Tool, ToolConfig, ToolContext};
use aura_model::{Message, ToolDefinition};
use std::path::Path;
use std::process::ExitCode;

#[cfg(all(test, target_os = "linux"))]
mod tests;

struct ScopedExecutor {
    context: ToolContext,
    tools: Vec<Box<dyn Tool>>,
}

impl ScopedExecutor {
    fn workspace_sandbox(root: &Path, workspace: &Path) -> anyhow::Result<Sandbox> {
        let workspace = workspace.canonicalize().context("resolving workspace")?;
        ensure!(workspace.is_dir(), "workspace is not a directory");
        let sandbox = Sandbox::new(workspace)?;
        let workspace = sandbox.root();
        ensure!(
            !root.starts_with(workspace) && !workspace.starts_with(root),
            "XYOLO root and workspace must be disjoint"
        );
        Ok(sandbox)
    }

    fn open(root: &Path, workspace: &Path) -> anyhow::Result<Self> {
        let sandbox = Self::workspace_sandbox(root, workspace)?;
        let grant = xyolo_authorize(root).context("authorizing private XYOLO root")?;
        Ok(Self {
            context: ToolContext::new(sandbox, ToolConfig::default()),
            tools: grant.into_isolated_tools(),
        })
    }

    fn definitions(&self) -> Vec<ToolDefinition> {
        self.tools.iter().map(|tool| tool.definition()).collect()
    }

    async fn dispatch(&self, call: &ToolCallInfo) -> ToolCallResult {
        let Some(tool) = self.tools.iter().find(|tool| tool.name() == call.name) else {
            return ToolCallResult::error(&call.id, "tool not available in isolated XYOLO run");
        };
        match tool.execute(&self.context, call.input.clone()).await {
            Ok(result) if result.ok => {
                ToolCallResult::success(&call.id, String::from_utf8_lossy(&result.stdout))
            }
            Ok(result) => ToolCallResult::error(&call.id, String::from_utf8_lossy(&result.stderr)),
            Err(error) => ToolCallResult::error(&call.id, error.to_string()),
        }
    }
}

#[async_trait::async_trait]
impl AgentToolExecutor for ScopedExecutor {
    async fn execute(&self, calls: &[ToolCallInfo]) -> Vec<ToolCallResult> {
        let mut results = Vec::with_capacity(calls.len());
        for call in calls {
            results.push(self.dispatch(call).await);
        }
        results
    }
}

fn validate(args: &HeadlessOptions, mode: AgentMode) -> anyhow::Result<()> {
    ensure!(mode == AgentMode::Agent, "XYOLO requires agent mode");
    ensure!(
        args.approval.is_none(),
        "do not combine XYOLO with --approval"
    );
    ensure!(
        args.resume.is_none() && !args.continue_session,
        "XYOLO requires a fresh run"
    );
    ensure!(
        args.allowed_tools.is_empty() && args.disallowed_tools.is_empty(),
        "XYOLO has a fixed tool set"
    );
    ensure!(
        args.output_format == OutputFormat::Text,
        "XYOLO supports text output only"
    );
    ensure!(
        args.max_cost_usd.is_none(),
        "XYOLO does not support a dollar budget"
    );
    Ok(())
}

pub(super) async fn run(
    prompt: &str,
    args: &HeadlessOptions,
    requested: Option<AgentMode>,
    root: &Path,
) -> anyhow::Result<ExitCode> {
    validate(args, aura_config::session_mode(requested))?;
    let limits = crate::long_run::LongRunSettings::from_env();
    ensure!(
        limits.max_turn_cost_usd.is_none(),
        "XYOLO cannot enforce a configured dollar budget"
    );
    let executor = ScopedExecutor::open(root, args.cwd.as_deref().unwrap_or(Path::new(".")))?;
    eprintln!("WARNING: scoped XYOLO lets this agent read and create files in {} without approval. Workspace access is read-only. No commands or delegation.", root.display());
    let prompt = read_prompt(prompt).await?;
    ensure!(!prompt.trim().is_empty(), "no prompt");
    let mut choice = choose_model(args).await?;
    choice.config.system_prompt =
        "Answer the user's prompt using only the supplied workspace and exchange-file tools."
            .into();
    if let Some(max) = args.max_turns {
        choice.config.max_iterations = max as usize;
    }
    let agent = AgentLoop::new(choice.config);
    let run = agent.run(
        choice.selection.provider.as_ref(),
        &executor,
        vec![Message::user(prompt)],
        executor.definitions(),
    );
    let result = if let Some(limit) = args.max_time.or(limits.turn_timeout) {
        tokio::time::timeout(limit, run)
            .await
            .context("XYOLO run timed out")??
    } else {
        run.await?
    };
    if let Some(error) = &result.llm_error {
        anyhow::bail!("{error}");
    }
    ensure!(
        result.stop_reason() == "end_turn",
        "XYOLO stopped: {}",
        result.stop_reason()
    );
    println!("{}", result.final_text);
    Ok(ExitCode::SUCCESS)
}
