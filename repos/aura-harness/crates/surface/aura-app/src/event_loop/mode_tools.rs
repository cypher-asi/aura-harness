//! `enter_plan_mode` and `exit_plan_mode`: an agent's own work mode as
//! agent tools.
//!
//! An agent that judges a plan should come first moves itself into plan
//! mode, and one that is to build moves itself out, so no session stays
//! in plan mode with nobody able to change it. An agent on this computer
//! calls them through its kernel ([`ModeTool`]); one on a cloud machine
//! through its hub ([`hub_tools`], run by `ChannelHubTools`). The event
//! loop carries the switch out ([`super::modes::self_switch`]).
//!
//! # Invariants
//!
//! - Either tool acts on the calling agent only, never on an agent named
//!   in the arguments or on the focused chat: they take no arguments.
//! - Both pass plan mode's ceiling (the kernel classes them as plain
//!   invocations), or an agent in plan mode could never leave it. What a
//!   caller may not do is refused by the loop, which leaves its mode as
//!   it was.
//! - A cloud call is marked read-only, so a node never holds it back.

use crate::event_loop::inbox::HubLink;
use crate::event_loop::modes::self_switch::ModeReply;
use crate::event_loop::subagents::AgentHub;
use crate::event_loop::LoopState;
use async_trait::async_trait;
use aura_core_protocol::cloud::HubTool;
use aura_core_types::{AgentId, ToolDefinition, ToolResult};
use aura_exec_tools::{Tool, ToolContext, ToolError};
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};

/// The name of the tool that moves its caller into plan mode.
pub(crate) const ENTER_PLAN_MODE_TOOL_NAME: &str = "enter_plan_mode";
/// The name of the tool that moves its caller out of plan mode.
pub(crate) const EXIT_PLAN_MODE_TOOL_NAME: &str = "exit_plan_mode";
/// How long a cloud call of either may take, in milliseconds.
const CLOUD_TIMEOUT_MS: u64 = 15_000;

/// One of the two mode tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeToolKind {
    /// `enter_plan_mode`
    Enter,
    /// `exit_plan_mode`
    Exit,
}

impl ModeToolKind {
    /// Both tools.
    pub const ALL: [Self; 2] = [Self::Enter, Self::Exit];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Enter => ENTER_PLAN_MODE_TOOL_NAME,
            Self::Exit => EXIT_PLAN_MODE_TOOL_NAME,
        }
    }

    fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    fn definition(self) -> ToolDefinition {
        let description = match self {
            Self::Enter => {
                "Move yourself into plan mode: from your next tool call on you research with \
                 read-only tools and write a plan with create_plan instead of changing code. \
                 Call it when the work in front of you is large or unclear enough that a plan \
                 should come first. Applies to you only."
            }
            Self::Exit => {
                "Leave plan mode and return to the mode you build in: from your next tool call \
                 on you may edit files, run commands, commit and ship. Call it when the work \
                 needs no plan, or when you were told to build. While a plan of yours waits for \
                 the user's review, call it only once the user or your coordinator tells you \
                 to build. Applies to you only."
            }
        };
        ToolDefinition::new(
            self.name(),
            description,
            json!({
                "type": "object", "properties": {}, "required": [],
                "additionalProperties": false
            }),
        )
    }

    /// Refuse `args` unless they are empty: neither tool takes any, so a
    /// call can't name another agent to act on.
    fn check_args(self, args: &Value) -> Result<(), String> {
        let empty = args.is_null() || args.as_object().is_some_and(serde_json::Map::is_empty);
        if empty {
            Ok(())
        } else {
            Err(format!(
                "{}: takes no arguments; it changes your own mode",
                self.name()
            ))
        }
    }
}

/// The mode tools' definitions, for a turn's tool list.
pub(crate) fn definitions() -> Vec<ToolDefinition> {
    ModeToolKind::ALL.map(ModeToolKind::definition).into()
}

/// The mode tools as hub tools, for an agent on a cloud machine. Both
/// are read-only for the node's mode gate: the hub decides them.
pub(crate) fn hub_tools() -> Vec<HubTool> {
    ModeToolKind::ALL
        .map(|kind| {
            let definition = kind.definition();
            HubTool {
                name: definition.name,
                description: definition.description,
                input_schema: definition.input_schema,
                read_only: true,
                timeout_ms: CLOUD_TIMEOUT_MS,
                node_transfer: None,
            }
        })
        .into()
}

/// Whether `name` is one of the mode tools.
pub(crate) fn is_mode_tool(name: &str) -> bool {
    ModeToolKind::of(name).is_some()
}

/// Run a cloud agent's call of `tool`, sent through its hub.
pub(crate) async fn call_for_hub(
    hub: &AgentHub,
    caller: AgentId,
    tool: &str,
    args: &Value,
) -> Result<Value, String> {
    let kind = ModeToolKind::of(tool).ok_or_else(|| format!("no mode tool {tool}"))?;
    kind.check_args(args)?;
    let reply = ask(hub, caller, kind).await?;
    Ok(json!({ "mode": reply.mode.name(), "note": reply.text }))
}

/// An agent tool's ask of the event loop, which owns the modes.
pub(crate) struct ModeAsk {
    pub(crate) caller: AgentId,
    pub(crate) kind: ModeToolKind,
    pub(crate) reply: oneshot::Sender<Result<ModeReply, String>>,
}

impl ModeAsk {
    /// Answer the ask on the loop.
    pub(crate) async fn handle(self, state: &mut LoopState<'_>) {
        if !self.reply.is_closed() {
            let result =
                crate::event_loop::modes::self_switch::handle(state, self.caller, self.kind).await;
            // The tool may have been cancelled while the switch ran.
            let _ = self.reply.send(result);
        }
    }
}

/// Where the event loop takes mode asks, installed once it runs.
pub(crate) type ModeSender = mpsc::UnboundedSender<ModeAsk>;

/// Ask the event loop of `hub` to switch `caller` as `kind` says.
pub(crate) async fn ask(
    hub: &AgentHub,
    caller: AgentId,
    kind: ModeToolKind,
) -> Result<ModeReply, String> {
    let asks = crate::event_loop::subagents::lock(&hub.loop_work.mode_asks)
        .clone()
        .ok_or("the mode can't be changed: the app's event loop isn't running")?;
    let (reply, answer) = oneshot::channel();
    asks.send(ModeAsk {
        caller,
        kind,
        reply,
    })
    .map_err(|_| "the mode can't be changed: the app's event loop has stopped")?;
    answer
        .await
        .map_err(|_| "the mode can't be changed: the app's event loop dropped the ask")?
}

/// `enter_plan_mode` or `exit_plan_mode` for the agents running on this
/// computer.
pub struct ModeTool {
    link: HubLink,
    kind: ModeToolKind,
}

impl ModeTool {
    #[must_use]
    pub fn new(link: HubLink, kind: ModeToolKind) -> Self {
        Self { link, kind }
    }
}

#[async_trait]
impl Tool for ModeTool {
    fn name(&self) -> &str {
        self.kind.name()
    }

    fn definition(&self) -> ToolDefinition {
        self.kind.definition()
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolResult, ToolError> {
        let name = self.kind.name();
        self.kind
            .check_args(&args)
            .map_err(ToolError::InvalidArguments)?;
        let (Some(caller), Some(hub)) = (ctx.caller_agent_id, self.link.hub()) else {
            let why = format!("{name}: the mode can't be changed in this runtime");
            return Ok(ToolResult::failure(name, why));
        };
        Ok(match ask(&hub, caller, self.kind).await {
            Ok(reply) => ToolResult::success(name, reply.text),
            Err(why) => ToolResult::failure(name, format!("{name}: {why}")),
        })
    }
}

#[cfg(test)]
mod tests;
