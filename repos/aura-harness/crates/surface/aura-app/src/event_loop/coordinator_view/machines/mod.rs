//! What a channel's coordinator can do about a member's cloud machine:
//! see how it is ([`CloudStatusTool`]) and replace one that is stuck
//! ([`CloudReplaceTool`]).
//!
//! ## Invariants
//!
//! - Targets are members of the caller's own channel
//!   ([`crate::event_loop::inbox::channel_member`]). Only status can also
//!   inspect the caller itself, identified by its trusted turn id.
//! - The tools only ask: the event loop owns the cloud, checks again
//!   what they checked, and does the work ([`desk`]).
//! - A replace never destroys work it couldn't account for without
//!   `accept_loss`, which the coordinator passes only after the user said
//!   yes; what would be lost comes back for it to show them.

pub(crate) mod desk;
#[cfg(test)]
mod tests;

pub(crate) use desk::{MachineAsk, MachineDesk};

use super::viewed_channel;
use crate::cloud::hub::UnsavedWork;
use crate::event_loop::subagents::{lock, AgentHub};
use crate::event_loop::HubLink;
use async_trait::async_trait;
use aura_core_types::{AgentId, ToolDefinition, ToolResult};
use aura_exec_tools::{Tool, ToolContext, ToolError};
use desk::{ReplaceAnswer, ReplaceAsk, Replacer};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;

/// A coordinator's view of a member's cloud machine.
pub(crate) const CLOUD_STATUS_TOOL_NAME: &str = "cloud_status";
/// A coordinator's replace of a stuck member's cloud machine.
pub(crate) const CLOUD_REPLACE_TOOL_NAME: &str = "cloud_replace";
/// Longest a tool waits for the event loop's answer.
const WAIT: Duration = Duration::from_secs(3 * 60);
/// What a result says when the machine couldn't be read.
const UNREAD_NOTE: &str =
    "The machine couldn't be read: only what the hub fetched at its last sleep is known.";

/// The tools' definitions, which a coordinator's turns offer.
#[must_use]
pub fn definitions() -> Vec<ToolDefinition> {
    let agent =
        json!({"type": "string", "description": "The member, by code (like RUS200) or name."});
    vec![
        ToolDefinition::new(
            CLOUD_STATUS_TOOL_NAME,
            "Check your own cloud placement or a member's. Without a dedicated machine, see if \
             placement is queued, starting or held. With one, see its state, cached claim and last claimed \
             node build. The cache cannot confirm a successful model turn. See any error, whether its node can be \
             reached (null if unknown), its free disk, whether the member is working or starting, when it was \
             last replaced, and the uncommitted or unpushed work on it. Changes nothing.",
            json!({"type": "object", "required": ["agent"], "properties": {
                "agent": {"type": "string", "description": "Use self or your own code for your machine, or a member's code or name."}
            }}),
        ),
        ToolDefinition::new(
            CLOUD_REPLACE_TOOL_NAME,
            "Replace a stuck member's cloud machine: destroy it and start the member on a \
             fresh one. The member keeps its id, records, owed reports and project. Only for \
             an idle member of your channel, at most once an hour each. Refused when the \
             machine holds uncommitted or unpushed work, or can't be checked: the answer lists \
             it. Tell the user and pass `accept_loss: true` only once they said yes.",
            json!({
                "type": "object",
                "required": ["agent", "reason"],
                "properties": {
                    "agent": agent,
                    "reason": {"type": "string", "description": "Why, as the member's chat and the channel see it."},
                    "accept_loss": {"type": "boolean", "description": "Replace even if work would be lost. Only with the user's yes."}
                }
            }),
        ),
    ]
}

/// `work` as the tools answer it.
#[must_use]
pub(crate) fn unsaved_json(work: &UnsavedWork) -> Value {
    json!({
        "machine": work.machine,
        "checked": work.checked,
        "unchecked_why": work.unchecked_why,
        "uncommitted": work.uncommitted,
        "unpushed": work.unpushed,
        "saved_at_last_sleep": {"files": work.saved_at_sleep, "at_ms": work.saved_at_ms},
        "loss": work.loss,
        "note": (!work.checked).then_some(UNREAD_NOTE),
    })
}

/// The hub, the caller and the channel it coordinates; or why not.
async fn scope(
    link: &HubLink,
    ctx: &ToolContext,
) -> Result<(Arc<AgentHub>, AgentId, String), String> {
    let refused = || "only a channel's coordinator acts on its members' machines".to_string();
    let (Some(caller), Some(hub)) = (ctx.caller_agent_id, link.hub()) else {
        return Err(refused());
    };
    let channel = viewed_channel(&hub, caller).await.ok_or_else(refused)?;
    Ok((hub, caller, channel))
}

/// Why `member` can't be acted on now, as far as the hub sees at once.
fn busy_now(hub: &AgentHub, member: AgentId, name: &str) -> Option<String> {
    if hub.is_working(member) {
        return Some(format!("{name} is working; wait until its turn ends"));
    }
    hub.status
        .is_starting(member)
        .then(|| format!("{name} is starting on its machine; wait until the start ends"))
}

/// Wait for the loop's answer on `answer`.
async fn answer_of<T>(answer: oneshot::Receiver<T>) -> Result<T, String> {
    match tokio::time::timeout(WAIT, answer).await {
        Ok(Ok(answer)) => Ok(answer),
        Ok(Err(_)) => Err("the app is shutting down".to_string()),
        Err(_) => Err(format!(
            "the app didn't answer in {} min; read cloud_status before asking again",
            WAIT.as_secs() / 60
        )),
    }
}

#[derive(Debug, Deserialize)]
struct StatusArgs {
    agent: String,
}

#[derive(Debug, Deserialize)]
struct ReplaceArgs {
    agent: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    accept_loss: bool,
}

/// `cloud_status`.
pub struct CloudStatusTool {
    link: HubLink,
}

impl CloudStatusTool {
    #[must_use]
    pub fn new(link: HubLink) -> Self {
        Self { link }
    }

    /// Resolve self only after the caller passed the channel scope check.
    /// Never look up an arbitrary machine by a caller-supplied code.
    fn own_status(hub: &AgentHub, caller: AgentId, target: &str) -> Option<String> {
        let target = target.trim().trim_start_matches('@');
        let registry = lock(&hub.registry);
        let me = registry.find(caller)?;
        let code = me.code.as_deref();
        (target.eq_ignore_ascii_case("self")
            || code.is_some_and(|code| code.eq_ignore_ascii_case(target)))
        .then(|| code.unwrap_or(&me.name).to_string())
    }
}

#[async_trait]
impl Tool for CloudStatusTool {
    fn name(&self) -> &str {
        CLOUD_STATUS_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        definitions().remove(0)
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolResult, ToolError> {
        let name = CLOUD_STATUS_TOOL_NAME;
        let args: StatusArgs = serde_json::from_value(args)
            .map_err(|e| ToolError::InvalidArguments(format!("{name}: {e}")))?;
        let fail = |why: String| Ok(ToolResult::failure(name, format!("{name}: {why}")));
        let (hub, caller, _) = match scope(&self.link, ctx).await {
            Ok(scope) => scope,
            Err(why) => return fail(why),
        };
        let (member, member_name) = if let Some(me) = Self::own_status(&hub, caller, &args.agent) {
            (caller, me)
        } else {
            match crate::event_loop::inbox::channel_member(&hub, caller, &args.agent).await {
                Ok(found) => found,
                Err(why) => return fail(why),
            }
        };
        let (reply, answer) = oneshot::channel();
        if !hub
            .coordinated
            .machines
            .ask(MachineAsk::Status { member, reply })
        {
            return fail("the app is shutting down".to_string());
        }
        match answer_of(answer).await {
            Ok(Ok(mut status)) => {
                status["member"] = json!(member_name);
                Ok(ToolResult::success(name, status.to_string()))
            }
            Ok(Err(why)) | Err(why) => fail(format!("{member_name}: {why}")),
        }
    }
}

/// `cloud_replace`.
pub struct CloudReplaceTool {
    link: HubLink,
}

impl CloudReplaceTool {
    #[must_use]
    pub fn new(link: HubLink) -> Self {
        Self { link }
    }
}

#[async_trait]
impl Tool for CloudReplaceTool {
    fn name(&self) -> &str {
        CLOUD_REPLACE_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        definitions().remove(1)
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolResult, ToolError> {
        let name = CLOUD_REPLACE_TOOL_NAME;
        let args: ReplaceArgs = serde_json::from_value(args)
            .map_err(|e| ToolError::InvalidArguments(format!("{name}: {e}")))?;
        let reason = args.reason.trim().to_string();
        if reason.is_empty() {
            return Err(ToolError::InvalidArguments(format!(
                "{name}: say why in `reason`"
            )));
        }
        let ask = match self.ask(ctx, &args.agent, reason, args.accept_loss).await {
            Ok(ask) => ask,
            Err(why) => return Ok(ToolResult::failure(name, format!("{name}: {why}"))),
        };
        match answer_of(ask.answer).await {
            Ok(answer) => Ok(replace_result(&ask.member_name, answer)),
            Err(why) => Ok(ToolResult::failure(name, format!("{name}: {why}"))),
        }
    }
}

/// A replace sent to the loop, and where its answer comes.
struct Sent {
    member_name: String,
    answer: oneshot::Receiver<ReplaceAnswer>,
}

impl CloudReplaceTool {
    /// Check the caller and the member, then hand the replace to the
    /// loop.
    async fn ask(
        &self,
        ctx: &ToolContext,
        agent: &str,
        reason: String,
        accept_loss: bool,
    ) -> Result<Sent, String> {
        let (hub, caller, channel_id) = scope(&self.link, ctx).await?;
        let (member, member_name) =
            crate::event_loop::inbox::channel_member(&hub, caller, agent).await?;
        if let Some(why) = busy_now(&hub, member, &member_name) {
            return Err(why);
        }
        let by = lock(&hub.registry).find(caller).map_or_else(
            || "the coordinator".to_string(),
            |found| found.code.clone().unwrap_or_else(|| found.name.clone()),
        );
        let (reply, answer) = oneshot::channel();
        let ask = ReplaceAsk {
            member,
            member_name: member_name.clone(),
            by: Replacer::Coordinator {
                id: caller,
                name: by,
                channel_id,
            },
            reason,
            accept_loss,
            reply,
        };
        if !hub.coordinated.machines.ask(MachineAsk::Replace(ask)) {
            return Err("the app is shutting down".to_string());
        }
        Ok(Sent {
            member_name,
            answer,
        })
    }
}

/// What `cloud_replace` answers for `member`.
fn replace_result(member: &str, answer: ReplaceAnswer) -> ToolResult {
    let name = CLOUD_REPLACE_TOOL_NAME;
    match answer {
        ReplaceAnswer::Started { machine, unsaved } => {
            let note = format!(
                "Machine {machine} is being destroyed and {member} starts on a fresh one. Its \
                 chat shows the steps; the channel hears how it ended."
            );
            let lost = (!unsaved.is_clean()).then(|| unsaved_json(&unsaved));
            let body = json!({"started": true, "member": member, "machine": machine, "lost": lost, "note": note});
            ToolResult::success(name, body.to_string())
        }
        ReplaceAnswer::Refused { why, unsaved } => {
            let body = json!({
                "refused": true,
                "member": member,
                "why": why,
                "unsaved": unsaved.as_ref().map(unsaved_json),
            });
            ToolResult::failure(name, body.to_string())
        }
    }
}
