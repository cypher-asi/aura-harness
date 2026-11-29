//! The coordinator's changes to its channel's merge queue: queue a failed
//! entry again, cancel or prioritize a waiting one, unpark one, and hold
//! or resume all landing ([`aura_exec_merge_queue::QueueAction`]).

use super::{coordinated_channel, HubLink};
use async_trait::async_trait;
use aura_core_types::{ToolDefinition, ToolResult};
use aura_exec_merge_queue::{EntryId, QueueAction};
use aura_exec_tools::{Tool, ToolContext, ToolError};

/// One of the coordinator's queue actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionKind {
    /// `queue_requeue`
    Requeue,
    /// `queue_cancel`
    Cancel,
    /// `queue_prioritize`
    Prioritize,
    /// `queue_unpark`
    Unpark,
    /// `queue_hold`
    Hold,
    /// `queue_resume`
    Resume,
}

impl ActionKind {
    /// Every action, in the order the tools are offered.
    pub const ALL: [Self; 6] = [
        Self::Requeue,
        Self::Cancel,
        Self::Prioritize,
        Self::Unpark,
        Self::Hold,
        Self::Resume,
    ];

    /// Its tool's name.
    #[must_use]
    pub const fn tool_name(self) -> &'static str {
        match self {
            Self::Requeue => "queue_requeue",
            Self::Cancel => "queue_cancel",
            Self::Prioritize => "queue_prioritize",
            Self::Unpark => "queue_unpark",
            Self::Hold => "queue_hold",
            Self::Resume => "queue_resume",
        }
    }

    const fn says(self) -> &'static str {
        match self {
            Self::Requeue => {
                "Queue a failed entry of your channel's merge queue again, at the end (after \
                 its owner fixed it, or when the failure wasn't the entry's: a flaky test, \
                 a broken main now fixed). Its owner is told."
            }
            Self::Cancel => {
                "Cancel a waiting entry of your channel's merge queue: it won't run; its \
                 branch and PR stay. Its owner is told. An entry under test can't be."
            }
            Self::Prioritize => {
                "Move a waiting entry of your channel's merge queue to the front: it runs next."
            }
            Self::Unpark => {
                "Let an entry parked behind a broken main run again (when main is fixed, or \
                 the park was wrong). It parks again if main still fails."
            }
            Self::Hold => {
                "Hold your channel's merge queue: no new run starts until queue_resume; one \
                 under way finishes. Say why."
            }
            Self::Resume => "Resume your channel's merge queue after queue_hold.",
        }
    }

    /// Its tool's definition.
    #[must_use]
    pub fn definition(self) -> ToolDefinition {
        let schema = match self {
            Self::Hold => serde_json::json!({
                "type": "object",
                "required": ["reason"],
                "properties": {"reason": {"type": "string", "description": "Why, as the QUEUE tab and the agents see it."}}
            }),
            Self::Resume => serde_json::json!({"type": "object", "properties": {}}),
            _ => serde_json::json!({
                "type": "object",
                "required": ["id"],
                "properties": {"id": {"type": "string", "description": "The entry's id from queue_status, like q160."}}
            }),
        };
        ToolDefinition::new(self.tool_name(), self.says(), schema)
    }

    /// [`Self::action`], for tests.
    #[cfg(test)]
    pub(crate) fn action_for_test(self, args: &serde_json::Value) -> Result<QueueAction, String> {
        self.action(args)
    }

    /// The action `args` ask for.
    fn action(self, args: &serde_json::Value) -> Result<QueueAction, String> {
        let text = |name: &str| {
            args.get(name)
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_string)
        };
        let id = || {
            text("id")
                .map(EntryId::new)
                .ok_or_else(|| "give the entry's `id` (like q160) from queue_status".to_string())
        };
        Ok(match self {
            Self::Requeue => QueueAction::Requeue { id: id()? },
            Self::Cancel => QueueAction::Cancel { id: id()? },
            Self::Prioritize => QueueAction::Prioritize { id: id()? },
            Self::Unpark => QueueAction::Unpark { id: id()? },
            Self::Hold => QueueAction::Hold {
                reason: text("reason").ok_or("say why in `reason`")?,
            },
            Self::Resume => QueueAction::Resume,
        })
    }
}

/// A coordinator's queue action tool.
pub struct QueueActionTool {
    link: HubLink,
    kind: ActionKind,
}

impl QueueActionTool {
    #[must_use]
    pub fn new(link: HubLink, kind: ActionKind) -> Self {
        Self { link, kind }
    }
}

#[async_trait]
impl Tool for QueueActionTool {
    fn name(&self) -> &str {
        self.kind.tool_name()
    }

    fn definition(&self) -> ToolDefinition {
        self.kind.definition()
    }

    async fn execute(
        &self,
        ctx: &ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let name = self.kind.tool_name();
        let action = self
            .kind
            .action(&args)
            .map_err(|why| ToolError::InvalidArguments(format!("{name}: {why}")))?;
        let refused = || {
            ToolResult::failure(
                name,
                format!("{name}: only a channel's coordinator changes its channel's queue"),
            )
        };
        let (Some(caller), Some(hub)) = (ctx.caller_agent_id, self.link.hub()) else {
            return Ok(refused());
        };
        let Some(channel) = coordinated_channel(&hub, caller).await else {
            return Ok(refused());
        };
        let by = super::super::subagents::lock(&hub.registry)
            .find(caller)
            .map_or_else(|| "the coordinator".to_string(), |agent| agent.name.clone());
        let done =
            crate::event_loop::factory::service::channel_act(&channel, action, &by, Some(caller))
                .await;
        Ok(match done {
            None => ToolResult::failure(name, "this channel's project has no merge queue"),
            Some(Err(error)) => {
                ToolResult::failure(name, format!("the queue couldn't be changed: {error}"))
            }
            Some(Ok(Err(refused))) => ToolResult::failure(name, refused.to_string()),
            Some(Ok(Ok(acted))) => ToolResult::success(
                name,
                serde_json::json!({
                    "done": acted.said,
                    "entry": acted
                        .entry
                        .as_ref()
                        .map(|entry| super::queue::entry_json(entry, chrono::Utc::now())),
                })
                .to_string(),
            ),
        })
    }
}
