//! A coordinator's read of what its members did ([`MemberLogTool`]), to
//! find out why one is stuck without reading its work: a recent turn as
//! its record keeps it, this app's log lines about it, or its cloud
//! machine's node log.
//!
//! ## Invariants
//!
//! - Only a channel's coordinator reads, and only members of its channel
//!   ([`crate::event_loop::inbox::channel_member`]).
//! - What it returns is redacted ([`aura_agent_trace::dataset::redact`])
//!   and at most [`MAX_CHARS`] long, [`DEFAULT_CHARS`] unless asked: its
//!   first line says what it is, and the newest part is kept, where
//!   trouble shows.
//! - A machine is read through the event loop, which owns the cloud,
//!   without waking it (`CloudHub::node_log`).

mod read;
#[cfg(test)]
mod tests;

use super::machines::desk::MachineAsk;
use crate::agent_definitions::MEMBER_LOG_TOOL_NAME;
use crate::event_loop::subagents::AgentHub;
use crate::event_loop::HubLink;
use async_trait::async_trait;
use aura_core_types::{AgentId, ToolDefinition, ToolResult};
use aura_exec_tools::{Tool, ToolContext, ToolError};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::sync::oneshot;

/// What an answer is cut to unless asked otherwise, in characters.
pub(crate) const DEFAULT_CHARS: usize = 2_000;
/// The most an answer may be, in characters.
pub(crate) const MAX_CHARS: usize = 4_000;
/// The least `max_chars` may ask for.
const MIN_CHARS: usize = 500;
/// How far back the turns read go: turn 1 is the latest.
pub(crate) const MAX_TURN: usize = 5;
/// Node log lines read from a machine.
const MACHINE_LINES: usize = 120;
/// Longest the loop may take to read a machine.
const WAIT: Duration = Duration::from_secs(90);

/// The tool's definition, which a coordinator's turns offer.
#[must_use]
pub(crate) fn definition() -> ToolDefinition {
    ToolDefinition::new(
        MEMBER_LOG_TOOL_NAME,
        "Read what a member of your channel did, to find out why it is stuck: `turns` (default) \
         a recent turn from its record (prompt, tool calls and results, errors, reply; `turn` 1 \
         is the latest), `app` this app's log lines about it, `machine` its cloud machine's node \
         log. Redacted, newest part kept. Read-only.",
        json!({
            "type": "object",
            "properties": {
                "member": {"type": "string", "description": "Its code."},
                "source": {"type": "string", "enum": ["turns", "app", "machine"]},
                "turn": {"type": "integer", "minimum": 1, "maximum": MAX_TURN},
                "max_chars": {"type": "integer", "minimum": MIN_CHARS, "maximum": MAX_CHARS, "description": "Default 2000."}
            },
            "required": ["member"]
        }),
    )
}

#[derive(Debug, Deserialize)]
struct Args {
    member: String,
    #[serde(default)]
    source: Source,
    #[serde(default)]
    turn: Option<usize>,
    #[serde(default)]
    max_chars: Option<usize>,
}

/// Where a read looks.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Source {
    /// The member's record
    #[default]
    Turns,
    /// This app's log
    App,
    /// Its cloud machine's node log
    Machine,
}

impl Source {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Turns => "turns",
            Self::App => "app",
            Self::Machine => "machine",
        }
    }
}

/// `member_log`.
pub struct MemberLogTool {
    link: HubLink,
}

impl MemberLogTool {
    #[must_use]
    pub fn new(link: HubLink) -> Self {
        Self { link }
    }
}

#[async_trait]
impl Tool for MemberLogTool {
    fn name(&self) -> &str {
        MEMBER_LOG_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        definition()
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolResult, ToolError> {
        let name = MEMBER_LOG_TOOL_NAME;
        let args: Args = serde_json::from_value(args)
            .map_err(|e| ToolError::InvalidArguments(format!("{name}: {e}")))?;
        let fail = |why: String| Ok(ToolResult::failure(name, format!("{name}: {why}")));
        let (Some(caller), Some(hub)) = (ctx.caller_agent_id, self.link.hub()) else {
            return fail("only a channel's coordinator reads its members' logs".to_string());
        };
        let (member, member_name) =
            match crate::event_loop::inbox::channel_member(&hub, caller, &args.member).await {
                Ok(found) => found,
                Err(why) => return fail(why),
            };
        let read = match args.source {
            Source::Turns => read::turns(&hub, member, args.turn.unwrap_or(1)).await,
            Source::App => read::app(member, &member_name).await,
            Source::Machine => machine_log(&hub, member).await,
        };
        let text = match read {
            Ok(text) => text,
            Err(why) => return fail(format!("{member_name}: {why}")),
        };
        let max = (args.max_chars.unwrap_or(DEFAULT_CHARS)).clamp(MIN_CHARS, MAX_CHARS);
        let body = answer(&member_name, args.source, &text, max);
        Ok(ToolResult::success(name, body.to_string()))
    }
}

/// The node log of `member`'s machine, as the loop reads it.
async fn machine_log(hub: &AgentHub, member: AgentId) -> Result<String, String> {
    let (reply, answer) = oneshot::channel();
    let ask = MachineAsk::Log {
        member,
        lines: MACHINE_LINES,
        reply,
    };
    if !hub.coordinated.machines.ask(ask) {
        return Err("the app is shutting down".to_string());
    }
    match tokio::time::timeout(WAIT, answer).await {
        Ok(Ok(read)) => read,
        Ok(Err(_)) => Err("the app is shutting down".to_string()),
        Err(_) => Err(format!("the app didn't answer in {}s", WAIT.as_secs())),
    }
}

/// What the tool answers for `member`'s `text` from `source`: redacted,
/// and cut to `max` characters ([`newest`]).
pub(crate) fn answer(member: &str, source: Source, text: &str, max: usize) -> Value {
    let (text, redacted) = aura_agent_trace::dataset::redact(text);
    let (text, cut) = newest(&text, max);
    let mut body = json!({"member": member, "source": source.as_str(), "text": text});
    if cut > 0 {
        body["cut_chars"] = json!(cut);
    }
    if redacted > 0 {
        body["redacted"] = json!(redacted);
    }
    body
}

/// Most characters kept of a cut text's first line.
const HEAD_CHARS: usize = 200;

/// `text` cut to at most `max` characters: its first line, which says
/// what it is, then as much of its end as fits, from a line's start.
/// Returns it with how many characters were left out.
pub(crate) fn newest(text: &str, max: usize) -> (String, usize) {
    let total = text.chars().count();
    if total <= max {
        return (text.to_string(), 0);
    }
    let (head, rest) = text.split_once('\n').unwrap_or(("", text));
    let head: String = head.chars().take(HEAD_CHARS).collect();
    // Room for the head, the note of what was left out and two newlines.
    let room = max.saturating_sub(head.chars().count() + 48);
    let skip = rest.chars().count().saturating_sub(room);
    let tail: String = rest.chars().skip(skip).collect();
    let tail = match tail.split_once('\n') {
        Some((_, after)) if !after.is_empty() => after.to_string(),
        _ => tail,
    };
    let cut = total.saturating_sub(head.chars().count() + tail.chars().count() + 1);
    (format!("{head}\n[{cut} characters left out]\n{tail}"), cut)
}
