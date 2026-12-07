//! Agent-scoped commands supported by the account protocol.
use aura_ui::events::SessionAction;
pub use aura_ui::{channel_mention, reply::ReplyTo};
use aura_ui::{
    events::Attachment,
    mode_command::{parse_approval_command, PermissionMode},
    UiEvent,
};
pub const COMMANDS: &[&str] = &[
    "/approval",
    "/attach",
    "/build",
    "/channels",
    "/chats",
    "/clear",
    "/compact",
    "/compare",
    "/cost",
    "/context",
    "/diff",
    "/help",
    "/history",
    "/init",
    "/members",
    "/mode",
    "/model",
    "/new",
    "/plan",
    "/resume",
    "/rewind",
    "/settings",
    "/status",
    "/thinking",
    "/todos",
];
pub fn submission(
    agent: &str,
    text: String,
    attachments: Vec<Attachment>,
    channel: bool,
) -> anyhow::Result<UiEvent> {
    let agent_id = agent.to_owned();
    if let Some(prompt) = aura_ui::plan_input::strip_plan(text.trim()) {
        if channel {
            return Ok(UiEvent::PlanInChannel {
                agent_id,
                text: prompt,
                attachments,
            });
        }
        if prompt.is_empty() && attachments.is_empty() {
            return Ok(UiEvent::TogglePlan(agent_id));
        }
        return Ok(UiEvent::SessionControl(
            agent_id,
            SessionAction::Plan(prompt, attachments),
        ));
    }
    if !text.trim_start().starts_with('/') {
        return Ok(message(agent_id, text, attachments));
    }
    slash(agent, &text, attachments.is_empty())
}
#[allow(clippy::too_many_lines)] // One dispatch table maps the shared command vocabulary to typed session events.
fn slash(agent: &str, text: &str, without_attachments: bool) -> anyhow::Result<UiEvent> {
    let agent_id = agent.to_owned();
    let (command, arg) = text
        .trim()
        .split_once(char::is_whitespace)
        .unwrap_or((text.trim(), ""));
    let arg = arg.trim();
    let argument = (!arg.is_empty()).then(|| arg.to_owned());
    anyhow::ensure!(
        without_attachments,
        "This command does not accept attachments"
    );
    let lower = command.to_ascii_lowercase();
    Ok(match lower.as_str() {
        "/new" | "/n" | "/clear" if arg.is_empty() => {
            UiEvent::SessionControl(agent_id, SessionAction::New)
        }
        "/model" if !arg.is_empty() => Preference::Model(arg.to_owned()).event(agent)?,
        "/thinking" => Preference::Thinking(arg.to_ascii_lowercase()).event(agent)?,
        "/compare" => UiEvent::Compare {
            agent_id,
            args: arg.into(),
        },
        "/rewind" => {
            let mut args = arg.split_whitespace();
            let turn = args.next().map(positive_index).transpose()?;
            let scope = args
                .next()
                .map(str::parse)
                .transpose()
                .map_err(anyhow::Error::msg)?
                .unwrap_or_default();
            anyhow::ensure!(
                args.next().is_none(),
                "Usage: /rewind [turn [code|chat|both]]"
            );
            UiEvent::Rewind {
                agent_id,
                turn,
                scope,
            }
        }
        "/approval" | "/approvals" => UiEvent::SetApproval {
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
        "/diff"
            if matches!(
                arg.to_ascii_lowercase().as_str(),
                "" | "last" | "turn" | "all" | "session"
            ) =>
        {
            UiEvent::Diff {
                agent_id,
                session: arg.eq_ignore_ascii_case("session") || arg.eq_ignore_ascii_case("all"),
            }
        }
        "/init" if arg.is_empty() => UiEvent::InitProject { agent_id },
        "/resume" => UiEvent::Resume {
            agent_id,
            index: argument.as_deref().map(positive_index).transpose()?,
        },
        _ => anyhow::bail!("Unsupported command or arguments: {command}"),
    })
}

pub const THINKING_LEVELS: &[&str] = &[
    "auto", "off", "minimal", "low", "medium", "high", "xhigh", "max",
];

fn positive_index(word: &str) -> anyhow::Result<usize> {
    let n = word.parse::<usize>()?;
    anyhow::ensure!(n > 0, "Expected a positive index");
    Ok(n)
}

fn message(agent_id: String, text: String, attachments: Vec<Attachment>) -> UiEvent {
    UiEvent::UserMessage {
        agent_id,
        text,
        attachments,
        shown: false,
    }
}

/// Changes from the settings pickers leave the message draft intact.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preference {
    Model(String),
    Thinking(String),
}
impl Preference {
    pub fn event(&self, agent: &str) -> anyhow::Result<UiEvent> {
        let action = match self {
            Self::Model(value) => {
                anyhow::ensure!(!value.trim().is_empty(), "Choose a model");
                SessionAction::Model(value.clone())
            }
            Self::Thinking(value) => {
                anyhow::ensure!(
                    THINKING_LEVELS.contains(&value.as_str()),
                    "Unknown thinking level"
                );
                SessionAction::Thinking((value != "auto").then(|| value.clone()))
            }
        };
        Ok(UiEvent::SessionControl(agent.into(), action))
    }
}
