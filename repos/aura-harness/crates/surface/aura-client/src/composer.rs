//! Agent-scoped commands supported by the account protocol.
pub use aura_ui::reply::ReplyTo;
use aura_ui::{
    events::Attachment,
    mode_command::{parse_approval_command, PermissionMode},
    UiEvent,
};
pub const COMMANDS: &[&str] = &[
    "/approval",
    "/build",
    "/compact",
    "/diff",
    "/init",
    "/mode",
    "/plan",
    "/resume",
];
pub fn submission(
    agent: &str,
    text: String,
    attachments: Vec<Attachment>,
    channel: bool,
) -> anyhow::Result<UiEvent> {
    let agent_id = agent.to_owned();
    if !text.trim_start().starts_with('/') {
        return Ok(message(agent_id, text, attachments));
    }
    let (command, arg) = text
        .trim()
        .split_once(char::is_whitespace)
        .unwrap_or((text.trim(), ""));
    let arg = arg.trim();
    let argument = (!arg.is_empty()).then(|| arg.to_owned());
    anyhow::ensure!(
        attachments.is_empty() || (command == "/plan" && channel),
        "This command does not accept attachments"
    );
    Ok(match command {
        "/plan" if arg.is_empty() => UiEvent::TogglePlan(agent_id),
        "/plan" if channel => UiEvent::PlanInChannel {
            agent_id,
            text: arg.into(),
            attachments,
        },
        "/approval" => UiEvent::SetApproval {
            agent_id,
            level: parse_approval_command(arg).map_err(|e| anyhow::anyhow!("{e}"))?,
        },
        "/mode" => UiEvent::SetMode {
            agent_id,
            mode: PermissionMode::parse(arg).map_err(|e| anyhow::anyhow!("{e}"))?,
        },
        "/build" => UiEvent::BuildPlan {
            agent_id,
            path: argument,
        },
        "/compact" => UiEvent::Compact {
            agent_id,
            focus: argument,
        },
        "/diff" if arg.is_empty() || arg == "session" => UiEvent::Diff {
            agent_id,
            session: arg == "session",
        },
        "/init" if arg.is_empty() => UiEvent::InitProject { agent_id },
        "/resume" => UiEvent::Resume {
            agent_id,
            index: argument.map(|a| a.parse()).transpose()?,
        },
        _ => anyhow::bail!("Unsupported command or arguments: {command}"),
    })
}

fn message(agent_id: String, text: String, attachments: Vec<Attachment>) -> UiEvent {
    UiEvent::UserMessage {
        agent_id,
        text,
        attachments,
        shown: false,
    }
}
