//! Commands typed in a cloud agent's TERMINAL tab. They run on the
//! agent's own machine and end in its terminal, as a local agent's do
//! (`event_loop::run_command`): what they printed and how they exited
//! come back as `CommandFinished`, then `Complete` lets the prompt go.
//! None of it goes to the chat as a message.
//!
//! Each line runs in a fresh shell in `$AURA_WORKSPACE`
//! ([`CloudHub::exec`]): a `cd` or an export lasts for that line only.

use crate::cloud::CloudHub;
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::LoopState;
use aura_core_types::AgentId;
use aura_engine_cloud::{CloudResult, ExecOutput};
use aura_ui::UiCommand;
use std::sync::Arc;
use tracing::info;

/// At most this many bytes of a command's stderr are shown.
const STDERR_SHOWN: usize = 4000;

/// Run `command` on cloud agent `agent`'s machine and show what it
/// printed in the agent's terminal.
pub(super) fn run_command(
    state: &LoopState<'_>,
    hub: Arc<CloudHub>,
    agent: AgentId,
    command: String,
) {
    info!(%agent, command = %command, "Running the user's command on the agent's machine");
    let ui = AgentUi::new(state.commands.clone(), agent);
    tokio::spawn(async move {
        let ran = hub.exec(agent, &command).await;
        ui.send(finished(ran)).await;
        ui.send(UiCommand::Complete).await;
    });
}

/// End a command for `agent` that can't run, `why`, in its terminal.
pub(super) async fn refuse_command(state: &LoopState<'_>, agent: AgentId, why: &str) {
    let ui = AgentUi::new(state.commands.clone(), agent);
    ui.send(UiCommand::CommandFinished {
        output: format!("aura: {why}\n"),
        exit_code: None,
    })
    .await;
    ui.send(UiCommand::Complete).await;
}

/// What the terminal shows of a command run on a machine: its stdout,
/// then its stderr, as a terminal shows both, and its exit code when it
/// failed. A call that never ran the command reads as the shell's own
/// error, as on this computer.
pub(super) fn finished(ran: CloudResult<ExecOutput>) -> UiCommand {
    match ran {
        Ok(out) => {
            let mut output = out.stdout_text();
            let stderr = out.stderr_tail(STDERR_SHOWN);
            if !stderr.is_empty() {
                if !output.is_empty() && !output.ends_with('\n') {
                    output.push('\n');
                }
                output.push_str(&stderr);
                output.push('\n');
            }
            UiCommand::CommandFinished {
                output,
                exit_code: (!out.success()).then_some(out.exit_code),
            }
        }
        Err(err) => UiCommand::CommandFinished {
            output: format!("aura: {err}\n"),
            exit_code: None,
        },
    }
}
