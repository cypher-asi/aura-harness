//! What a channel's coordinator can do to its members themselves
//! ([`ManageMembersTool`]): archive finished ones and bring archived ones
//! back, stop a turn, retry a held one now, and choose whether one goes
//! on with zOS credits at its Claude plan's limit.
//!
//! ## Invariants
//!
//! - Only a channel's coordinator acts, and only on members of its own
//!   channel ([`crate::event_loop::inbox::channel_member`], and
//!   [`crate::event_loop::inbox::archived_member`] to unarchive).
//! - What costs the user money, `fallback_zos`, needs `user_approved`:
//!   the coordinator asked the user first.
//! - An `archive` is the coordinator's own call and is never refused for
//!   unsaved work: the member's work is checkpointed first, and what
//!   couldn't be saved is in the answer, the member's chat and the
//!   channel ([`crate::event_loop::checkpoints::unsaved`]).
//! - It doesn't wake its caller: the caller's assignments to a member it
//!   archives or stops are taken back first, so nobody tells it what it
//!   did. Each member's chat says what was done to it.
//! - An answer is a line per outcome, naming the members it holds.

mod desk;
#[cfg(test)]
mod tests;

pub(crate) use desk::{MemberAction, MemberAsk, MemberDesk, RETRY_EVERY};

use crate::agent_definitions::MANAGE_MEMBERS_TOOL_NAME;
use crate::event_loop::checkpoints::unsaved::{self, Unsaved};
use crate::event_loop::inbox;
use crate::event_loop::subagents::AgentHub;
use crate::event_loop::HubLink;
use async_trait::async_trait;
use aura_core_types::{AgentId, ToolDefinition, ToolResult};
use aura_exec_tools::{Tool, ToolContext, ToolError};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::oneshot;

/// Most members one call acts on.
pub(crate) const MAX_MEMBERS: usize = 20;
/// Most characters of a reason the members' chats show.
const REASON_CHARS: usize = 200;
/// Longest the loop may take: archiving lets go of worktrees and machines.
const WAIT: Duration = Duration::from_secs(120);
/// Why a call that isn't a coordinator's is refused.
const NOT_COORDINATOR: &str = "only a channel's coordinator acts on its members";

/// The tool's definition, which a coordinator's turns offer.
#[must_use]
pub(crate) fn definition() -> ToolDefinition {
    ToolDefinition::new(
        MANAGE_MEMBERS_TOOL_NAME,
        "Act on channel members: `archive` (saves unshipped work first, then archives either \
         way; the answer says what wasn't saved), `unarchive`, `stop` a turn or cancel a start \
         (releases its machine and takes back your work), `retry` a hold, `move_local` or \
         `move_cloud` (request, not confirmation), `fallback_zos` spend zOS credits at a Claude \
         plan limit (only with the user's yes and `user_approved`), `fallback_off`.",
        json!({
            "type": "object",
            "properties": {
                "action": {"type": "string", "enum": MemberAction::NAMES},
                "members": {"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": MAX_MEMBERS},
                "reason": {"type": "string"},
                "user_approved": {"type": "boolean"}
            },
            "required": ["action", "members"]
        }),
    )
}

#[derive(Debug, Deserialize)]
struct Args {
    action: MemberAction,
    members: Vec<String>,
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    user_approved: bool,
}

/// `manage_members`.
pub struct ManageMembersTool {
    link: HubLink,
}

impl ManageMembersTool {
    #[must_use]
    pub fn new(link: HubLink) -> Self {
        Self { link }
    }
}

#[async_trait]
impl Tool for ManageMembersTool {
    fn name(&self) -> &str {
        MANAGE_MEMBERS_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        definition()
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolResult, ToolError> {
        let name = MANAGE_MEMBERS_TOOL_NAME;
        let args: Args = serde_json::from_value(args)
            .map_err(|e| ToolError::InvalidArguments(format!("{name}: {e}")))?;
        let answer = match (ctx.caller_agent_id, self.link.hub()) {
            (Some(caller), Some(hub)) => run(&hub, caller, &args).await,
            _ => Err(NOT_COORDINATOR.to_string()),
        };
        Ok(match answer {
            Ok(body) => ToolResult::success(name, body.to_string()),
            Err(why) => ToolResult::failure(name, format!("{name}: {why}")),
        })
    }
}

/// Check the call, find its members and hand them to the loop. Returns
/// the answer.
async fn run(hub: &Arc<AgentHub>, caller: AgentId, args: &Args) -> Result<Value, String> {
    if let Some(why) = refusal(args) {
        return Err(why);
    }
    if !inbox::coordinates(hub, caller).await {
        return Err(NOT_COORDINATOR.to_string());
    }
    let mut outcomes = Vec::new();
    let mut found: Vec<(AgentId, String)> = Vec::new();
    for target in distinct(&args.members) {
        let looked = match args.action {
            MemberAction::Unarchive => inbox::archived_member(hub, caller, target).await,
            _ => inbox::channel_member(hub, caller, target).await,
        };
        match looked {
            Ok((member, _)) if found.iter().any(|(id, _)| *id == member) => {}
            Ok(member) => found.push(member),
            Err(why) => outcomes.push((target.to_string(), Err(why))),
        }
    }
    let mut left = Vec::new();
    if args.action == MemberAction::Archive {
        left = saved_first(hub, &found).await;
    }
    if !found.is_empty() {
        let members = found.iter().map(|(member, _)| *member).collect();
        let asked = ask_loop(hub, caller, args, members).await;
        // Said even when the loop's answer was lost: the archive may
        // have gone through.
        let unsaved = show_unsaved(hub, left).await;
        let done = asked?.into_iter().zip(&found).map(|(outcome, (id, _))| {
            let lost = unsaved.iter().find(|(member, _)| member == id);
            match (outcome, lost) {
                (Ok(done), Some((_, lost))) => Ok(format!("{done}; not saved: {lost}")),
                (outcome, _) => outcome,
            }
        });
        let done: Vec<_> = done.collect();
        outcomes.extend(found.into_iter().map(|(_, name)| name).zip(done));
    }
    Ok(json!({"action": args.action.as_str(), "results": grouped(&outcomes)}))
}

/// Resolve the exact queued id again at dispatch, not a possibly reused name.
pub(crate) async fn check_move_member(
    hub: &Arc<AgentHub>,
    by: AgentId,
    member: AgentId,
) -> Result<(), String> {
    let (current, _) = inbox::channel_member(hub, by, &member.to_hex()).await?;
    if current != member {
        return Err("it is no longer a member of your channel".into());
    }
    match crate::event_loop::subagents::lock(&hub.registry).find(member) {
        Some(agent) if !agent.archived => Ok(()),
        Some(_) => Err("it has been archived".into()),
        None => Err("it is no longer an agent here".into()),
    }
}

/// Checkpoint each of `found` before it is archived (R2). None is held
/// back: returns the members whose archive goes ahead with work the
/// remote doesn't have, and what that work is.
async fn saved_first(hub: &AgentHub, found: &[(AgentId, String)]) -> Vec<(AgentId, Unsaved)> {
    let mut left = Vec::new();
    for &(member, _) in found {
        if let Some(unsaved) = unsaved::save_before_archive(hub, member).await {
            left.push((member, unsaved));
        }
    }
    left
}

/// Say in the chat and channel of each of `left` that is archived now
/// what its archive went ahead without. Returns that, per member, for
/// the caller's answer.
async fn show_unsaved(hub: &AgentHub, left: Vec<(AgentId, Unsaved)>) -> Vec<(AgentId, String)> {
    let mut said = Vec::with_capacity(left.len());
    for (member, unsaved) in left {
        let archived = crate::event_loop::subagents::lock(&hub.registry)
            .find(member)
            .is_some_and(|agent| agent.archived);
        if archived {
            unsaved::show(hub, member, &unsaved.note()).await;
            said.push((member, unsaved.sentence()));
        }
    }
    said
}

/// Why the call is refused before any member is looked up.
fn refusal(args: &Args) -> Option<String> {
    let named = distinct(&args.members).len();
    if named == 0 {
        return Some("name at least one member".to_string());
    }
    if named > MAX_MEMBERS {
        return Some(format!("at most {MAX_MEMBERS} members a call"));
    }
    let unapproved = args.action == MemberAction::FallbackZos && !args.user_approved;
    unapproved.then(|| {
        "zOS credits cost the user money: ask the user, then call again with \
         `user_approved: true`"
            .to_string()
    })
}

/// The members `named`, trimmed, each once (any case).
fn distinct(named: &[String]) -> Vec<&str> {
    let mut seen: Vec<&str> = Vec::new();
    for name in named.iter().map(|name| name.trim()) {
        if !name.is_empty() && !seen.iter().any(|s| s.eq_ignore_ascii_case(name)) {
            seen.push(name);
        }
    }
    seen
}

/// Hand `members` to the loop for `args`' action. Returns each one's
/// outcome, in order.
async fn ask_loop(
    hub: &AgentHub,
    by: AgentId,
    args: &Args,
    members: Vec<AgentId>,
) -> Result<Vec<Result<String, String>>, String> {
    let (reply, answer) = oneshot::channel();
    let reason = args
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|reason| !reason.is_empty())
        .map(|reason| reason.chars().take(REASON_CHARS).collect());
    let ask = MemberAsk {
        action: args.action,
        by,
        members,
        reason,
        reply,
    };
    if !hub.coordinated.members.ask(ask) {
        return Err("the app is shutting down".to_string());
    }
    match tokio::time::timeout(WAIT, answer).await {
        Ok(Ok(done)) => Ok(done),
        Ok(Err(_)) => Err("the app is shutting down".to_string()),
        Err(_) => Err(format!(
            "the app didn't answer in {}s; their chats show what was done",
            WAIT.as_secs()
        )),
    }
}

/// `outcomes`, each a member's name and what was done or why not, as
/// lines: one per outcome, naming its members, what was done first.
pub(crate) fn grouped(outcomes: &[(String, Result<String, String>)]) -> Vec<String> {
    let mut groups: Vec<(bool, &str, Vec<&str>)> = Vec::new();
    for (name, outcome) in outcomes {
        let (done, text) = match outcome {
            Ok(text) => (true, text.as_str()),
            Err(why) => (false, why.as_str()),
        };
        match groups.iter_mut().find(|(d, t, _)| *d == done && *t == text) {
            Some((_, _, names)) => names.push(name),
            None => groups.push((done, text, vec![name])),
        }
    }
    groups.sort_by_key(|(done, _, _)| !done);
    groups
        .into_iter()
        .map(|(done, text, names)| {
            let names = names.join(", ");
            if done {
                format!("{names}: {text}")
            } else {
                format!("{names}: not done, {text}")
            }
        })
        .collect()
}
