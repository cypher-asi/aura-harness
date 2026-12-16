//! `list_models` and `select_model`: the model picker as agent tools.
//!
//! An agent sees the model its next turn runs on and the picker's
//! choices, picks one for its own chat, or drops its pick to follow the
//! default again. An agent on this computer calls them through its kernel
//! ([`ModelPickerTool`]); one on a cloud machine through its hub
//! ([`hub_tools`], run by `ChannelHubTools`).
//!
//! # Invariants
//!
//! - The picker acts on the calling agent only, never on an agent named
//!   in the arguments, the focused chat or the application default.
//! - A change applies from the caller's next turn: the event loop reads
//!   the pick when it dispatches a turn, never during one.
//! - A refused choice (not in the picker, unavailable, a local model for
//!   a cloud agent) leaves every pick as it was.

use crate::event_loop::inbox::HubLink;
use crate::event_loop::subagents::AgentHub;
use crate::event_loop::LoopState;
use async_trait::async_trait;
use aura_core_protocol::cloud::HubTool;
use aura_core_types::{AgentId, ToolDefinition, ToolResult};
use aura_exec_tools::{Tool, ToolContext, ToolError};
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};

/// The listing tool's name.
pub(crate) const LIST_MODELS_TOOL_NAME: &str = "list_models";
/// The selecting tool's name.
pub(crate) const SELECT_MODEL_TOOL_NAME: &str = "select_model";
/// The `select_model` id that drops the caller's own pick.
const FOLLOW_DEFAULT: &str = "default";
/// How long a cloud call of either may take, in milliseconds.
const CLOUD_TIMEOUT_MS: u64 = 15_000;

/// What an agent asks of its picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PickerAction {
    /// Show the caller's model and the picker's choices.
    List,
    /// Pin the caller's next turns to this picker id.
    Select(String),
    /// Drop the caller's own pick, following what it inherits again.
    FollowDefault,
}

/// One of the two picker tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelToolKind {
    /// `list_models`
    List,
    /// `select_model`
    Select,
}

impl ModelToolKind {
    /// Both tools.
    pub const ALL: [Self; 2] = [Self::List, Self::Select];

    fn name(self) -> &'static str {
        match self {
            Self::List => LIST_MODELS_TOOL_NAME,
            Self::Select => SELECT_MODEL_TOOL_NAME,
        }
    }

    fn of(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    fn definition(self) -> ToolDefinition {
        let (description, properties, required) = match self {
            Self::List => (
                "Show the model your next turn runs on, why (your own selection, one you \
                 inherit, or the default), and the models the picker offers with whether \
                 each is available to you now.",
                json!({}),
                json!([]),
            ),
            Self::Select => (
                "Choose the model your next turns run on: an id from list_models whose \
                 available is true, or \"default\" to drop your own selection and follow \
                 the default again. Applies to you only, from your next turn.",
                json!({"id": {
                    "type": "string",
                    "description": "A model id from list_models, or \"default\""
                }}),
                json!(["id"]),
            ),
        };
        ToolDefinition::new(
            self.name(),
            description,
            json!({
                "type": "object", "properties": properties, "required": required,
                "additionalProperties": false
            }),
        )
    }

    /// What `args` ask of the picker, or why they are refused.
    fn action(self, args: &Value) -> Result<PickerAction, String> {
        let fields = args.as_object();
        match self {
            Self::List if fields.is_some_and(serde_json::Map::is_empty) => Ok(PickerAction::List),
            Self::Select => match fields.filter(|f| f.len() == 1).and_then(|f| f.get("id")) {
                Some(Value::String(id)) if id.trim() == FOLLOW_DEFAULT => {
                    Ok(PickerAction::FollowDefault)
                }
                Some(Value::String(id)) if !id.trim().is_empty() => {
                    Ok(PickerAction::Select(id.trim().to_owned()))
                }
                _ => Err(format!(
                    "{SELECT_MODEL_TOOL_NAME}: expected only a model id from \
                     {LIST_MODELS_TOOL_NAME}, or \"{FOLLOW_DEFAULT}\""
                )),
            },
            Self::List => Err(format!("{LIST_MODELS_TOOL_NAME}: takes no arguments")),
        }
    }
}

/// The picker tools' definitions, for a turn's tool list.
pub(crate) fn definitions() -> Vec<ToolDefinition> {
    ModelToolKind::ALL.map(ModelToolKind::definition).into()
}

/// The picker tools as hub tools, for an agent on a cloud machine.
/// `list_models` is read-only for the mode gate; `select_model` changes
/// the agent's configuration.
pub(crate) fn hub_tools() -> Vec<HubTool> {
    ModelToolKind::ALL
        .map(|kind| {
            let definition = kind.definition();
            HubTool {
                name: definition.name,
                description: definition.description,
                input_schema: definition.input_schema,
                read_only: kind == ModelToolKind::List,
                timeout_ms: CLOUD_TIMEOUT_MS,
                node_transfer: None,
            }
        })
        .into()
}

/// Whether `name` is one of the picker tools.
pub(crate) fn is_model_tool(name: &str) -> bool {
    ModelToolKind::of(name).is_some()
}

/// Run a cloud agent's call of `tool`, sent through its hub.
pub(crate) async fn call_for_hub(
    hub: &AgentHub,
    caller: AgentId,
    tool: &str,
    args: &Value,
) -> Result<Value, String> {
    let kind = ModelToolKind::of(tool).ok_or_else(|| format!("no model tool {tool}"))?;
    ask(hub, caller, kind.action(args)?).await
}

/// An agent tool's ask of the event loop, which owns the picks.
pub(crate) struct PickerAsk {
    pub(crate) caller: AgentId,
    pub(crate) action: PickerAction,
    pub(crate) reply: oneshot::Sender<Result<Value, String>>,
}

impl PickerAsk {
    /// Answer the ask on the loop.
    pub(crate) async fn handle(self, state: &mut LoopState<'_>) {
        if !self.reply.is_closed() {
            let result = state.model_picker(self.caller, &self.action).await;
            // The tool may have been cancelled while the picker ran.
            let _ = self.reply.send(result);
        }
    }
}

/// Where the event loop takes picker asks, installed once it runs.
pub(crate) type PickerSender = mpsc::UnboundedSender<PickerAsk>;

/// Ask the event loop of `hub` to carry out `action` for `caller`.
pub(crate) async fn ask(
    hub: &AgentHub,
    caller: AgentId,
    action: PickerAction,
) -> Result<Value, String> {
    let picker = crate::event_loop::subagents::lock(&hub.loop_work.picker)
        .clone()
        .ok_or("model picker unavailable: the app's event loop isn't running")?;
    let (reply, answer) = oneshot::channel();
    picker
        .send(PickerAsk {
            caller,
            action,
            reply,
        })
        .map_err(|_| "model picker unavailable: the app's event loop has stopped")?;
    answer
        .await
        .map_err(|_| "model picker unavailable: the app's event loop dropped the ask")?
}

/// `list_models` or `select_model` for the agents running on this
/// computer.
pub struct ModelPickerTool {
    link: HubLink,
    kind: ModelToolKind,
}

impl ModelPickerTool {
    #[must_use]
    pub fn new(link: HubLink, kind: ModelToolKind) -> Self {
        Self { link, kind }
    }
}

#[async_trait]
impl Tool for ModelPickerTool {
    fn name(&self) -> &str {
        self.kind.name()
    }

    fn definition(&self) -> ToolDefinition {
        self.kind.definition()
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolResult, ToolError> {
        let name = self.kind.name();
        let action = self
            .kind
            .action(&args)
            .map_err(ToolError::InvalidArguments)?;
        let (Some(caller), Some(hub)) = (ctx.caller_agent_id, self.link.hub()) else {
            let why = format!("{name}: model picker unavailable in this runtime");
            return Ok(ToolResult::failure(name, why));
        };
        Ok(match ask(&hub, caller, action).await {
            Ok(value) => ToolResult::success(name, value.to_string()),
            Err(why) => ToolResult::failure(name, format!("{name}: {why}")),
        })
    }
}

#[cfg(test)]
mod tests;
