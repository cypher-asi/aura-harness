//! `assign`: how a channel's coordinator hands work to the channel's
//! members ([`AssignTool`]).

use super::*;

/// What `assign` is called with.
#[derive(Debug, Deserialize)]
pub(crate) struct AssignArgs {
    /// Code of the member to give the work to
    #[serde(default)]
    pub to: Option<String>,
    /// Permanent agent to start a new member from
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default)]
    pub subject: String,
    pub prompt: String,
    #[serde(default)]
    pub todo_id: Option<String>,
    /// Take back the work given to `to` that it hasn't started, instead
    /// of giving it more
    #[serde(default)]
    pub withdraw: bool,
    /// Start the member's work on a fresh conversation (`true`), or carry
    /// its conversation on (`false`); unset, [`fresh_by_default`] decides
    #[serde(default)]
    pub fresh: Option<bool>,
}

/// `assign`: how a channel's coordinator hands work to the channel's
/// members ([`assign`]).
pub struct AssignTool {
    link: HubLink,
}

impl AssignTool {
    #[must_use]
    pub fn new(link: HubLink) -> Self {
        Self { link }
    }
}

#[async_trait]
impl Tool for AssignTool {
    fn name(&self) -> &str {
        ASSIGN_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        // Turns offer the schema listing the current permanent agents.
        self.link
            .hub()
            .and_then(|hub| assign_tool_definition(&lock(&hub.definitions)))
            .unwrap_or_else(|| {
                ToolDefinition::new(
                    ASSIGN_TOOL_NAME,
                    "Hand a piece of the channel's work to a member.",
                    serde_json::json!({"type": "object"}),
                )
            })
    }

    async fn execute(
        &self,
        ctx: &ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let args: AssignArgs = serde_json::from_value(args)
            .map_err(|e| ToolError::InvalidArguments(format!("assign: {e}")))?;
        let (Some(caller), Some(hub)) = (ctx.caller_agent_id, self.link.hub()) else {
            return Ok(ToolResult::failure(
                ASSIGN_TOOL_NAME,
                "assign: only a channel's coordinator assigns work",
            ));
        };
        Ok(match assign(&hub, caller, args).await {
            Ok(said) => ToolResult::success(ASSIGN_TOOL_NAME, said),
            Err(said) => ToolResult::failure(ASSIGN_TOOL_NAME, said),
        })
    }
}

/// Hand the work `args` describe from the coordinator `caller` to a member
/// of its channel: the one `to` names, else a new one started from the
/// permanent agent `agent`. Returns what the coordinator is told, once
/// what changed is on disk, so a crash loses nothing it was told.
///
/// # Errors
/// What the coordinator is told when nothing was assigned.
pub(crate) async fn assign(
    hub: &Arc<AgentHub>,
    caller: AgentId,
    args: AssignArgs,
) -> Result<String, String> {
    let said = assign_now(hub, caller, args).await;
    super::saved::persist(hub).await;
    said
}

/// [`assign`], before it is saved.
async fn assign_now(
    hub: &Arc<AgentHub>,
    caller: AgentId,
    args: AssignArgs,
) -> Result<String, String> {
    let circle = circle(hub, caller)
        .await
        .filter(Circle::coordinates)
        .ok_or_else(|| "assign: only a channel's coordinator assigns work".to_string())?;
    if args.withdraw {
        return take_back(hub, caller, &circle, &args);
    }
    let brief = brief_of(&args)?;
    let (peer, new) = assignee(hub, caller, &circle, &args).await?;
    let subject = Some(args.subject.as_str()).filter(|subject| !subject.trim().is_empty());
    let fresh = starts_fresh(hub, peer.agent.agent_id, new, &args, brief);
    let sent = send(
        hub,
        &circle,
        InboxKind::Assignment,
        &peer,
        subject,
        brief,
        args.todo_id.as_deref(),
    );
    let mut taken_from = Vec::new();
    if sent.is_ok() {
        if fresh {
            super::fresh::mark_last_assignment_fresh(hub, peer.agent.agent_id);
        }
        title_member(hub, peer.agent.agent_id, subject, brief);
        if let Some(todo) = args.todo_id.as_deref() {
            taken_from = super::withdraw::withdraw_todo(hub, caller, peer.agent.agent_id, todo);
        }
    }
    // A new member shows even when its work could not be sent.
    hub.send_agent_list().await;
    sent?;
    let status = status_of(hub, &peer, new);
    let mut said = format!(
        "Assigned to {} ({status}). Its report will arrive in your inbox.",
        peer.agent.full()
    );
    if !taken_from.is_empty() {
        said.push_str(&format!(
            " Took the todo back from {}: what it hadn't started won't start.",
            codes(&circle, &taken_from)
        ));
    }
    Ok(said)
}

/// `assign` with `withdraw`: take back what the coordinator `caller` gave
/// the member `args.to` that it hasn't started.
///
/// # Errors
/// What the coordinator is told when `to` names no member.
fn take_back(
    hub: &AgentHub,
    caller: AgentId,
    circle: &Circle,
    args: &AssignArgs,
) -> Result<String, String> {
    let to = named(args.to.as_deref())
        .ok_or_else(|| "assign: name the member to take work back from in `to`".to_string())?;
    let peer = circle
        .find(&to)
        .filter(|peer| peer.relation == Relation::Member)
        .ok_or_else(|| no_member(circle, &to))?;
    let taken = super::withdraw::withdraw(hub, caller, peer.agent.agent_id);
    let who = peer.agent.full();
    Ok(match taken {
        0 => format!("{who} owes you no assignment; nothing to take back."),
        n => format!(
            "Took back {n} assignment(s) from {who}: what it hasn't started won't start. Work \
             already under way is not stopped and still reports."
        ),
    })
}

/// The codes, as `circle` names them, of `agents`.
fn codes(circle: &Circle, agents: &[AgentId]) -> String {
    let names: Vec<String> = agents
        .iter()
        .map(|agent| {
            circle
                .find(&agent.to_hex())
                .map_or_else(|| agent.to_hex()[..8].to_string(), |peer| peer.agent.full())
        })
        .collect();
    names.join(", ")
}

/// The member of `circle`, the channel the coordinator `caller` runs, that
/// the work `args` describe goes to, and whether it is new: the member
/// `to` names, else one started from the permanent agent `agent`.
///
/// # Errors
/// What the coordinator is told when `args` name no member, or no agent
/// to start one from.
async fn assignee(
    hub: &Arc<AgentHub>,
    caller: AgentId,
    circle: &Circle,
    args: &AssignArgs,
) -> Result<(Peer, bool), String> {
    match (named(args.to.as_deref()), named(args.agent.as_deref())) {
        (Some(to), _) => {
            let peer = circle
                .find(&to)
                .filter(|peer| peer.relation == Relation::Member)
                .cloned()
                .ok_or_else(|| no_member(circle, &to))?;
            Ok((peer, false))
        }
        (None, Some(definition)) => Ok((start_member(hub, caller, &definition).await?, true)),
        (None, None) => Err(
            "assign: name a member in `to`, or a permanent agent in `agent` \
                    to start a new member"
                .to_string(),
        ),
    }
}

/// `field` trimmed, when that leaves anything.
fn named(field: Option<&str>) -> Option<String> {
    field
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// How soon the member `peer`, `new` or not, starts the work assigned.
fn status_of(hub: &AgentHub, peer: &Peer, new: bool) -> &'static str {
    if new {
        "new member"
    } else if hub.is_working(peer.agent.agent_id) {
        "busy: it starts when free"
    } else {
        "starting now"
    }
}

/// What the coordinator of `circle` is told when `to` names no member.
fn no_member(circle: &Circle, to: &str) -> String {
    let members: Vec<String> = circle
        .peers
        .iter()
        .filter(|peer| peer.relation == Relation::Member)
        .map(|peer| peer.agent.full())
        .collect();
    let slug = circle.slug();
    if members.is_empty() {
        format!(
            "assign: #{slug} has no member `{to}`, nor any other yet; name a permanent agent in \
             `agent` to start one"
        )
    } else {
        format!(
            "assign: #{slug} has no member `{to}`. Members: {}. Or name a permanent agent in \
             `agent` to start a new one.",
            members.join(", ")
        )
    }
}

/// The brief `args` give, refused when empty.
fn brief_of(args: &AssignArgs) -> Result<&str, String> {
    let brief = args.prompt.trim();
    if brief.is_empty() {
        return Err(
            "assign: the prompt is empty; brief the goal, the context and what done looks like"
                .to_string(),
        );
    }
    Ok(brief)
}

/// Whether the work `args` assign starts member `agent` (`new` when just
/// started) on a fresh conversation: never a new member's, else as the
/// coordinator says, else [`fresh_by_default`].
fn starts_fresh(hub: &AgentHub, agent: AgentId, new: bool, args: &AssignArgs, brief: &str) -> bool {
    let subject = Some(args.subject.as_str()).filter(|subject| !subject.trim().is_empty());
    !new && args
        .fresh
        .unwrap_or_else(|| fresh_by_default(hub, agent, subject, brief))
}

/// Whether new work on `subject` (else `brief`) starts member `agent` on a
/// fresh conversation when the coordinator doesn't say: when it names
/// other work than the member's last assignment. The member's title is
/// that assignment's ([`title_member`]), and it is kept between runs; an
/// assignment on the same work is a follow-up and carries on.
fn fresh_by_default(hub: &AgentHub, agent: AgentId, subject: Option<&str>, brief: &str) -> bool {
    use aura_agent::titles::{fallback_title, sanitize, MAX_TITLE_CHARS};
    let wanted = subject
        .and_then(|subject| sanitize(subject, MAX_TITLE_CHARS))
        .unwrap_or_else(|| fallback_title(brief));
    let registry = lock(&hub.registry);
    let last = registry.find(agent).and_then(|found| found.title.clone());
    last.is_some_and(|last| !last.trim().eq_ignore_ascii_case(wanted.trim()))
}

/// Title the member `agent` after the work just assigned to it: `subject`,
/// else the start of `brief`. A member's title is what the channel shows it
/// working on, so each assignment's replaces the last one's.
fn title_member(hub: &AgentHub, agent: AgentId, subject: Option<&str>, brief: &str) {
    use aura_agent::titles::{fallback_title, sanitize, MAX_TITLE_CHARS};
    let title = subject
        .and_then(|subject| sanitize(subject, MAX_TITLE_CHARS))
        .unwrap_or_else(|| fallback_title(brief));
    if let Err(error) = lock(&hub.registry).set_title(agent, &title) {
        warn!(
            agent = %agent.to_hex(),
            error = %error,
            "Could not title a channel member after its assignment"
        );
    }
}

/// Start a new member of the channel `coordinator` runs from the
/// permanent agent `definition`; [`assign`] shows it in the agent lists.
async fn start_member(
    hub: &Arc<AgentHub>,
    coordinator: AgentId,
    definition: &str,
) -> Result<Peer, String> {
    let definition = match lock(&hub.definitions).get(definition) {
        Some(found) if !found.is_coordinator() => found.name.clone(),
        Some(_) => {
            return Err(
                "assign: coordinators only run channels; pick another permanent agent".to_string(),
            )
        }
        None => {
            return Err(format!(
                "assign: there is no permanent agent `{definition}`"
            ))
        }
    };
    let adding = Arc::clone(hub);
    let added =
        tokio::task::spawn_blocking(move || channels::add_agent(&adding, coordinator, &definition))
            .await;
    let agent = match added {
        Ok(Ok(agent)) => agent,
        Ok(Err(error)) => return Err(format!("assign: could not start a new member: {error:#}")),
        Err(error) => return Err(format!("assign: could not start a new member: {error}")),
    };
    Ok(Peer {
        agent: Named::of(&agent),
        relation: Relation::Member,
    })
}
