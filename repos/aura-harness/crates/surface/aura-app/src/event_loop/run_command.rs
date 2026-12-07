//! Commands the user types in a chat's TERMINAL tab.
//!
//! A typed line runs in the user's own shell, in the chat's terminal
//! ([`super::user_terminal`]): in the folder the chat works in, with `cd`
//! carried over between lines. It is the user's command, not an agent's
//! tool call, so it doesn't go through the agent's kernel and none of
//! the agents' `run_command` policy (allowlist, sandbox, push guard)
//! applies; agents' own calls keep all of it. It runs in a
//! pseudo-terminal as wide as the chat, so the TUI can show its output as
//! a terminal would. The call and its result (without ANSI styling) are
//! then appended to the conversation as a tool-use / tool-result pair, so
//! the agent sees what the user ran, and the command line is kept in the
//! chat's notes so a chat rebuilt from the record still lists it.
//!
//! [`process_user_proposal`] still runs a user-made proposal through the
//! kernel, for the task checks (`super::task_check`).

use super::agent_events::AgentUi;
use super::agents::AgentSession;
use super::user_terminal::{Ran, Terminals};
use aura_agent_kernel::{Kernel, KernelError, ProcessResult};
use aura_core_types::{ToolProposal, Transaction};
use aura_exec_tools::{LiveOutput, UserCommandRun};
use aura_model::{ContentBlock, Message, Role, ToolResultContent};
use aura_ui::{ansi::strip_ansi, UiCommand};
use serde_json::{json, Value};
use std::sync::Arc;
use tracing::{error, info};

/// Tool used for commands typed by the user.
pub(crate) const RUN_COMMAND_TOOL: &str = "run_command";

/// `ToolProposal::source` for proposals that come from the user.
pub(crate) const USER_SOURCE: &str = "user";

/// `tool_use_id` prefix of proposals that come from the user.
const USER_TOOL_USE_PREFIX: &str = "user_";

/// Whether `tool_use_id` belongs to a command the user typed.
pub(crate) fn is_user_tool_use(tool_use_id: &str) -> bool {
    tool_use_id.starts_with(USER_TOOL_USE_PREFIX)
}

/// Characters that need a shell to interpret.
pub(crate) const SHELL_SYNTAX: &[char] = &[
    '|', '&', ';', '<', '>', '(', ')', '$', '`', '\\', '"', '\'', '*', '?', '[', ']', '{', '}',
    '~', '#', '=', '%', '\n',
];

/// `run_command` arguments for a typed command line, run in a terminal
/// `tty_cols` wide when given.
///
/// Plain commands use the direct `program` + `args` form; anything with
/// shell syntax uses the opt-in `shell_script` form.
pub(crate) fn command_args(command: &str, tty_cols: Option<u16>) -> Value {
    let mut args = if command.contains(SHELL_SYNTAX) {
        json!({ "shell_script": command, "allow_shell": true })
    } else {
        let mut words = command.split_whitespace();
        let program = words.next().unwrap_or_default();
        let args: Vec<&str> = words.collect();
        json!({ "program": program, "args": args })
    };
    if let Some(cols) = tty_cols {
        args["tty_cols"] = json!(cols);
    }
    args
}

/// Build the tool proposal for a typed command.
pub(crate) fn user_command_proposal(command: &str, tty_cols: Option<u16>) -> ToolProposal {
    let tool_use_id = format!("{USER_TOOL_USE_PREFIX}{}", uuid::Uuid::new_v4().simple());
    ToolProposal::new(
        tool_use_id,
        RUN_COMMAND_TOOL,
        command_args(command, tty_cols),
    )
    .with_source(USER_SOURCE)
}

/// Enqueue `proposal` in the agent's inbox and process it through the kernel.
pub(crate) async fn process_user_proposal(
    kernel: &Kernel,
    proposal: &ToolProposal,
) -> Result<(Transaction, ProcessResult), KernelError> {
    let store = kernel.store();
    let agent_id = kernel.agent_id;
    let tx = Transaction::tool_proposal(agent_id, proposal)
        .map_err(|e| KernelError::Serialization(e.to_string()))?;
    store
        .enqueue_tx(&tx)
        .map_err(|e| KernelError::Store(format!("enqueue_tx: {e}")))?;
    let (token, dequeued) = store
        .dequeue_tx(agent_id)
        .map_err(|e| KernelError::Store(format!("dequeue_tx: {e}")))?
        .ok_or_else(|| KernelError::Internal("command was enqueued but not found".into()))?;
    if dequeued.hash != tx.hash {
        return Err(KernelError::Internal(
            "inbox returned a different transaction than the command".into(),
        ));
    }
    let result = kernel.process_dequeued(dequeued.clone(), token).await?;
    Ok((dequeued, result))
}

/// What the terminal shows for a command's tool output: its output text
/// and, when it failed, its exit code.
///
/// Command results arrive as the `{ ok, exit_code, stdout, stderr }`
/// envelope. Anything else is an error from before the command ran
/// (policy, spawn), shown the way a shell reports its own errors.
pub(crate) fn terminal_output(content: &str, is_error: bool) -> (String, Option<i32>) {
    let Some(envelope) = serde_json::from_str::<Value>(content)
        .ok()
        .filter(|v| v.get("stdout").is_some())
    else {
        let text = if is_error {
            format!("aura: {content}\n")
        } else {
            content.to_string()
        };
        return (text, None);
    };
    let field = |key: &str| envelope.get(key).and_then(Value::as_str).unwrap_or("");
    let mut output = field("stdout").to_string();
    output.push_str(field("stderr"));
    let ok = envelope
        .get("ok")
        .and_then(Value::as_bool)
        .unwrap_or(!is_error);
    let exit_code = envelope
        .get("exit_code")
        .and_then(Value::as_i64)
        .and_then(|code| i32::try_from(code).ok())
        .filter(|_| !ok);
    (output, exit_code)
}

/// `content` with ANSI styling removed from the envelope's output fields,
/// for the model's copy of the result.
pub(crate) fn model_content(content: &str) -> String {
    let Ok(mut envelope) = serde_json::from_str::<Value>(content) else {
        return strip_ansi(content);
    };
    let Some(fields) = envelope.as_object_mut() else {
        return strip_ansi(content);
    };
    for key in ["stdout", "stderr"] {
        if let Some(Value::String(text)) = fields.get_mut(key) {
            *text = strip_ansi(text);
        }
    }
    envelope.to_string()
}

/// What streamed output says of a command the user stopped.
const STOPPED_LINE: &str = "[STOPPED] The command was stopped before it finished.";

/// Run `command`, typed in `session`'s chat, in the chat's terminal of
/// `terminals`, `cols` wide.
pub(super) async fn run_user_command(
    session: &mut AgentSession,
    terminals: &Terminals,
    command: &str,
    cols: u16,
    ui: &AgentUi,
) {
    info!(command = %command, cols, "Running user command");
    let agent = session.agent_id();
    let home = session.kernel.agent_workspace();
    let typed_in = terminals.dir(agent, &home).await;
    crate::chat_notes::record_command(agent, command, &typed_in);
    let proposal = user_command_proposal(command, Some(cols));
    let output = LiveOutput::new(Arc::new(ui.command_output()), proposal.tool_use_id.clone());
    let ran = terminals.run(agent, &home, command, cols, output).await;
    let (content, is_error) = match ran {
        Ok(ran) => {
            ui.send_if_shown(UiCommand::SetShellDir(ran.cwd.clone()))
                .await;
            let (output, exit_code) = shown_output(&ran.run);
            ui.send(UiCommand::CommandFinished { output, exit_code })
                .await;
            (envelope(&ran), ran.run.exit_code != 0)
        }
        Err(why) => {
            error!(%agent, error = %why, "The user's command did not run");
            ui.send(UiCommand::CommandFinished {
                output: format!("aura: {why}\n"),
                exit_code: None,
            })
            .await;
            (why, true)
        }
    };

    session.messages.push(Message::new(
        Role::Assistant,
        vec![ContentBlock::tool_use(
            proposal.tool_use_id.clone(),
            proposal.tool,
            proposal.args,
        )],
    ));
    session.messages.push(Message::tool_results(vec![(
        proposal.tool_use_id,
        ToolResultContent::text(model_content(&content)),
        is_error,
    )]));

    ui.send(UiCommand::Complete).await;
}

/// What the terminal shows of `run`: its output, with a line saying it
/// was stopped when it was, and its exit code when it failed.
pub(crate) fn shown_output(run: &UserCommandRun) -> (String, Option<i32>) {
    let mut output = run.output.clone();
    if run.stopped {
        if !output.is_empty() && !output.ends_with('\n') {
            output.push('\n');
        }
        output.push_str(STOPPED_LINE);
        output.push('\n');
    }
    (output, (run.exit_code != 0).then_some(run.exit_code))
}

/// The agent's copy of what a typed line did, in the `run_command`
/// result envelope, with the folder the terminal is in after it.
fn envelope(ran: &Ran) -> String {
    let (stdout, _) = shown_output(&ran.run);
    json!({
        "ok": ran.run.exit_code == 0,
        "exit_code": ran.run.exit_code,
        "stdout": stdout,
        "stderr": "",
        "cwd": ran.cwd.display().to_string(),
    })
    .to_string()
}

#[cfg(test)]
mod tests;
