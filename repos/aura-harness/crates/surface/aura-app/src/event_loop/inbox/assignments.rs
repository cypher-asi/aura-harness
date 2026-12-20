//! `assign`: how a channel's coordinator hands work to the channel's
//! members ([`AssignTool`]).

use super::*;
use aura_exec_tools::todo::ASSIGNED_TO;

/// What `assign` is called with.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct AssignArgs {
    /// Code of the member to give the work to
    #[serde(default)]
    pub to: Option<String>,
    /// Permanent agent to start a new member from
    #[serde(default)]
    pub agent: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub subject: String,
    pub prompt: String,
    #[serde(default)]
    pub attachments: Option<serde_json::Value>,
    #[serde(default)]
    pub todo_id: Option<String>,
    /// Take back the work given to `to` that it hasn't started, instead
    /// of giving it more
    #[serde(default, deserialize_with = "null_as_default")]
    pub withdraw: bool,
    /// Start the member's work on a fresh conversation (`true`), or carry
    /// its conversation on (`false`); unset, it carries on ([`starts_fresh`])
    #[serde(default)]
    pub fresh: Option<bool>,
    /// Where a new member started from `agent` runs, over the channel's
    /// placement; unset, it runs where the channel's does
    /// ([`super::placement`])
    #[serde(default)]
    pub placement: Option<aura_store_db::ChannelPlacement>,
    /// How the work reaches `to` when it is busy; unset, a fix or tweak of
    /// the task it is on goes into its running turn
    /// ([`super::follow_up`])
    #[serde(default)]
    pub delivery: Option<DeliveryMode>,
    /// Plan only: the member's plan waits for the user's review before
    /// anything is built ([`super::plan_only`])
    #[serde(default, deserialize_with = "null_as_default")]
    pub plan_only: bool,
}

/// Providers may encode an unused field as JSON null instead of omitting it.
fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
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

fn validate_target(args: &AssignArgs) -> Result<(), String> {
    super::placement::refuse_moving(args)?;
    if named(args.to.as_deref()).is_some() && named(args.agent.as_deref()).is_some() {
        return Err(
            "assign: give an existing member in `to` or a new member's `agent`, not both".into(),
        );
    }
    Ok(())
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
    validate_target(&args)?;
    if args.withdraw {
        return take_back(hub, caller, &circle, &args).await;
    }
    let brief = brief_of(&args)?;
    refuse_fresh_follow_up(&args)?;
    let refs = crate::event_loop::uploads::forwarded(hub, caller, brief, args.attachments.as_ref())
        .await?;
    let (peer, new) = assignee(hub, caller, &circle, &args).await?;
    let subject = Some(args.subject.as_str()).filter(|subject| !subject.trim().is_empty());
    let fresh = starts_fresh(new, &args);
    let plan_only = super::plan_only::is_plan_only(hub, caller, args.plan_only);
    let text = super::plan_only::brief_for(brief, plan_only);
    let letter = Letter {
        subject,
        refs: &refs,
        todo: args.todo_id.as_deref(),
        delivery: args.delivery,
        fresh,
        follows_on: !fresh && !plan_only,
        ..Letter::new(InboxKind::Assignment, &text)
    };
    let sent = super::plan_only::send_assignment(hub, &circle, &peer, letter, plan_only);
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
    let sent = sent?;
    let status = status_of(hub, &peer, new, sent.mode);
    let mut said = format!(
        "{ASSIGNED_TO}{} ({status}).{}{} Its report will arrive in your inbox.",
        peer.agent.full(),
        super::placement::placement_note(args.placement.filter(|_| new)),
        super::plan_only::said_note(plan_only),
    );
    said.push_str(&took_back_note(hub, caller, &circle, &taken_from).await);
    Ok(said)
}

/// What the coordinator `caller` of `circle` is told of the members
/// `taken_from`, whose todo went to another: nothing when there are none.
async fn took_back_note(
    hub: &AgentHub,
    caller: AgentId,
    circle: &Circle,
    taken_from: &[AgentId],
) -> String {
    if taken_from.is_empty() {
        return String::new();
    }
    let mut said = format!(
        " Took the todo back from {}: what it hadn't started won't start.",
        codes(circle, taken_from)
    );
    said.push_str(&cancel_idle_starts(hub, caller, circle, taken_from).await);
    said
}

/// Cancel the start of each of `members`, of `circle`, whose todo the
/// coordinator `caller` handed to another member, when that was all it
/// had. Returns what the coordinator is told of them.
async fn cancel_idle_starts(
    hub: &AgentHub,
    caller: AgentId,
    circle: &Circle,
    members: &[AgentId],
) -> String {
    let mut said = String::new();
    for &member in members {
        if let Some(start) = super::withdraw::cancel_start_if_idle(hub, caller, member).await {
            said.push_str(&format!(" {}: {start}", codes(circle, &[member])));
        }
    }
    said
}

/// `assign` with `withdraw`: take back what the coordinator `caller` gave
/// the member `args.to` that it hasn't started. A member still starting
/// for only that work stops starting ([`super::withdraw::cancel_start_if_idle`]).
///
/// # Errors
/// What the coordinator is told when `to` names no member.
async fn take_back(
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
    let member = peer.agent.agent_id;
    if let Some(said) = super::plan_only::withdraw_review(hub, caller, member).await {
        return Ok(said);
    }
    let taken = super::withdraw::withdraw(hub, caller, member);
    let who = peer.agent.full();
    let mut said = match taken {
        0 => format!("{who} owes you no assignment; nothing to take back."),
        n => format!(
            "Took back {n} assignment(s) from {who}: what it hasn't started won't start. Work \
             already under way is not stopped and still reports."
        ),
    };
    if taken > 0 {
        if let Some(start) = super::withdraw::cancel_start_if_idle(hub, caller, member).await {
            said.push(' ');
            said.push_str(&start);
        }
    }
    Ok(said)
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
        (None, Some(definition)) => Ok((
            start_member(hub, caller, &definition, args.placement).await?,
            true,
        )),
        (None, None) => Err(
            "assign: name a member in `to`, or a permanent agent in `agent` \
                    to start a new member"
                .to_string(),
        ),
    }
}

/// `field` trimmed, when that leaves anything.
pub(super) fn named(field: Option<&str>) -> Option<String> {
    field
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// How soon the member `peer`, `new` or not, starts the work assigned:
/// when it is busy, as `mode` gets it there ([`super::follow_up`]).
fn status_of(hub: &AgentHub, peer: &Peer, new: bool, mode: DeliveryMode) -> String {
    let agent = peer.agent.agent_id;
    if new {
        "new member".into()
    } else if hub.is_working(agent) {
        match (mode, hub.standing.queued(agent).unwrap_or(0)) {
            (DeliveryMode::Inject, _) => "busy: added to its running turn at its next step".into(),
            (DeliveryMode::Interrupt, _) => {
                "busy: its running turn stops and restarts on this".into()
            }
            (DeliveryMode::Queue, 0) => "busy: it starts when free".into(),
            (DeliveryMode::Queue, ahead) => {
                format!("busy, {ahead} queued ahead: it starts after those")
            }
        }
    } else if let Some(why) = hub.recovery.plan_wait(agent) {
        let until = crate::event_loop::recover::plan_wait_until(&why);
        let on = held_on(&why);
        format!("held on a plan limit ({on}): this waits until {until}")
    } else if let Some(why) = hub.recovery.sign_in_wait(agent) {
        let on = held_on(&why);
        format!("held for a sign-in ({on}): this waits until one works again")
    } else if hub.recovery.cloud_binary_wait(agent) {
        "held for the cloud binary: this waits until it is rebuilt".into()
    } else if hub.recovery.manual_start_wait(agent) {
        "held for cloud access: this waits for a manual retry".into()
    } else if hub.recovery.is_held(agent) {
        "held for a retry: this waits until it carries on".into()
    } else {
        "starting now".into()
    }
}

/// The account the hold reason `why` names, or that it names none.
fn held_on(why: &str) -> String {
    use crate::event_loop::recover::account;
    account::account_text(&account::held_accounts(why).1)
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

/// Refuse a `fresh` assignment sent into a running turn or stopping one:
/// a fresh conversation can only start once the member is free.
///
/// # Errors
/// What the coordinator is told.
fn refuse_fresh_follow_up(args: &AssignArgs) -> Result<(), String> {
    let into_turn = matches!(
        args.delivery,
        Some(DeliveryMode::Inject | DeliveryMode::Interrupt)
    );
    if args.fresh == Some(true) && into_turn {
        return Err(
            "assign: `fresh` work starts a new conversation, so it can only wait for \
             the member's turn to end; drop `fresh`, or set `delivery` to `queue`"
                .to_string(),
        );
    }
    Ok(())
}

/// Whether the work `args` assign starts its member (`new` when just
/// started) on a fresh conversation: never a new member's, else only when
/// the coordinator says. A new task goes to a new member, so work for a
/// member it has is a fix or tweak of its task, which builds on what the
/// member did.
fn starts_fresh(new: bool, args: &AssignArgs) -> bool {
    !new && args.fresh.unwrap_or(false)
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
/// permanent agent `definition`, running where `chosen` says when given;
/// [`assign`] shows it in the agent lists.
async fn start_member(
    hub: &Arc<AgentHub>,
    coordinator: AgentId,
    definition: &str,
    chosen: Option<aura_store_db::ChannelPlacement>,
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
    if let Some(why) = super::placement::refuse_placement(hub, chosen).await {
        return Err(why);
    }
    let adding = Arc::clone(hub);
    let added = tokio::task::spawn_blocking(move || {
        channels::add_agent_placed(&adding, coordinator, &definition, chosen)
    })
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
