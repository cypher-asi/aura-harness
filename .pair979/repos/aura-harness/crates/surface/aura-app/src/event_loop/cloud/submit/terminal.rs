//! Commands typed in a cloud agent's TERMINAL tab. They run on the
//! agent's own machine and end in its terminal, as a local agent's do
//! (`event_loop::run_command`): what they printed and how they exited
//! come back as `CommandFinished`, then `Complete` lets the prompt go.
//! None of it goes to the chat as a message; the line and the folder it
//! was typed in go to the chat's notes, as a local line's do, so a chat
//! rebuilt later still lists it.
//!
//! The terminal is one shell session, as a local one is
//! ([`crate::event_loop::user_terminal`]): each line is a command of its
//! own on the machine, started in the folder and with the exported
//! variables the last line ended with, so `cd`, `export`, `unset` and
//! `cd -` carry over. Its folder is kept across a restart of the app;
//! its variables are not. A line that ends its shell (`exit`) leaves the
//! terminal as it was.

use crate::cloud::CloudHub;
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::run_command::shown_output;
use crate::event_loop::user_terminal::{Ran, COMMAND_TIMEOUT};
use crate::event_loop::LoopState;
use aura_core_types::AgentId;
use aura_engine_cloud::machine_env::WORKSPACE_DIR;
use aura_ui::UiCommand;
use std::path::Path;
use std::sync::Arc;
use tracing::{info, warn};

/// Run `command` on cloud agent `agent`'s machine, in its terminal, and
/// show what it printed there.
pub(super) async fn run_command(
    state: &LoopState<'_>,
    hub: Arc<CloudHub>,
    agent: AgentId,
    command: String,
) {
    info!(%agent, command = %command, "Running the user's command on the agent's machine");
    let ui = AgentUi::new(state.commands.clone(), agent).with_shown(state.hub.record_panel.clone());
    let home = Path::new(WORKSPACE_DIR);
    let typed_in = state.terminals.cloud_dir(agent, home).await;
    crate::chat_notes::record_command(agent, &command, &typed_in);
    let terminals = Arc::clone(&state.terminals);
    tokio::spawn(async move {
        let ran = terminals
            .run_on_machine(agent, home, &command, |line, stdin| async move {
                hub.exec_with_input(agent, &line, Some(stdin), COMMAND_TIMEOUT)
                    .await
                    .map_err(|err| err.to_string())
            })
            .await;
        if let Ok(ran) = &ran {
            ui.send_if_shown(UiCommand::SetShellDir(ran.cwd.clone()))
                .await;
        }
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

/// What the terminal shows of a line run on a machine: its stdout, then
/// its stderr, as a terminal shows both, and its exit code when it
/// failed. A call that never ran the line reads as the shell's own
/// error, as on this computer.
pub(super) fn finished(ran: Result<Ran, String>) -> UiCommand {
    let (output, exit_code) = match ran {
        Ok(ran) => shown_output(&ran.run),
        Err(why) => {
            warn!(error = %why, "The user's command did not run on the agent's machine");
            (format!("aura: {why}\n"), None)
        }
    };
    UiCommand::CommandFinished { output, exit_code }
}
