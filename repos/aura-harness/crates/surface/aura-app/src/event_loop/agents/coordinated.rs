//! A coordinator's `manage_members`, on the event loop's side
//! ([`crate::event_loop::coordinator_view::members`]): archive and
//! unarchive, stop, retry and plan-limit fallbacks of its channel's
//! members. Each member's chat says what was done to it; the coordinator
//! hears only the tool's answer.
//!
//! The user's Retry, from an agent's menu ([`UiEvent::RetryAgent`]), is
//! the same retry ([`retry_held`]), its outcome shown as a notice.
//!
//! [`UiEvent::RetryAgent`]: aura_ui::UiEvent::RetryAgent

use super::*;
use crate::event_loop::coordinator_view::members::{MemberAction, MemberAsk, RETRY_EVERY};
use crate::event_loop::handlers::{system_message, zid_signed_in};
use crate::event_loop::{cloud, inbox, recover};
use aura_model::PlanLimitFallback;
use aura_ui::host::PlacementView;

/// Do what `ask` asks to each of its members in turn, then answer.
pub(crate) async fn handle_member_ask(state: &mut LoopState<'_>, ask: MemberAsk) {
    let MemberAsk {
        action,
        by,
        members,
        reason,
        reply,
    } = ask;
    let mut outcomes = Vec::with_capacity(members.len());
    for member in members {
        let outcome = act(state, action, by, member).await;
        if let Some(line) = chat_line(action, reason.as_deref()).filter(|_| outcome.is_ok()) {
            AgentUi::new(state.commands.clone(), member)
                .send(system_message(line))
                .await;
        }
        outcomes.push(outcome);
    }
    let listed = matches!(
        action,
        MemberAction::Archive
            | MemberAction::Unarchive
            | MemberAction::ArchiveChecked
            | MemberAction::ArchiveFinished(_)
    );
    if listed && outcomes.iter().any(Result::is_ok) {
        send_agent_list(state).await;
    }
    let _ = reply.send(outcomes);
}

/// Do `action` to `member` for its coordinator `by`. Returns what was
/// done, or why not.
async fn act(
    state: &mut LoopState<'_>,
    action: MemberAction,
    by: AgentId,
    member: AgentId,
) -> Result<String, String> {
    // Channel membership does not confer control of another user's
    // machine. Moves and archives check ownership in their own handlers.
    if matches!(
        action,
        MemberAction::Unarchive
            | MemberAction::Stop
            | MemberAction::Retry
            | MemberAction::FallbackZos
            | MemberAction::FallbackOff
    ) {
        let root = state.cloud.machine_root(member).unwrap_or(member);
        if let Some(why) = cloud::archive_refusal(state, &[root]) {
            return Err(why);
        }
    }
    match action {
        MemberAction::MoveLocal => request_move(state, by, member, PlacementView::Local).await,
        MemberAction::MoveCloud => request_move(state, by, member, PlacementView::Cloud).await,
        MemberAction::Archive => archive(state, by, member).await,
        MemberAction::Unarchive => unarchive(state, member).await,
        MemberAction::Stop => stop(state, by, member).await,
        MemberAction::Retry => retry(state, member).await,
        MemberAction::FallbackZos => fallback(state, member, PlanLimitFallback::Zos).await,
        MemberAction::FallbackOff => fallback(state, member, PlanLimitFallback::Off).await,
        MemberAction::CancelStart => cancel_withdrawn_start(state, member).await,
        MemberAction::CancelReview => {
            crate::event_loop::factory::review::cancel(state, by, member).await
        }
        MemberAction::ArchiveChecked => super::archive_checked(state, member).await,
        MemberAction::ArchiveFinished(ticket) => {
            super::finished::archive_verified(state, member, ticket).await
        }
    }
}

/// A saved placement can still be asleep or waiting for a claim.
fn ready_in_cloud(state: &LoopState<'_>, member: AgentId) -> bool {
    state
        .cloud
        .hub()
        .is_some_and(|hub| hub.ready_placement_identity(member).is_some())
}

/// Recheck the resolved member when the loop takes the ask: it may have
/// left the channel or been archived while the ask waited.
async fn request_move(
    state: &mut LoopState<'_>,
    by: AgentId,
    member: AgentId,
    destination: PlacementView,
) -> Result<String, String> {
    let hex = member.to_hex();
    crate::event_loop::coordinator_view::members::check_move_member(&state.hub, by, member).await?;
    if destination == PlacementView::Local && state.hub.is_cloud_hub() {
        return Err(crate::hub_mode::RUNS_NO_AGENTS.into());
    }
    if state.hub.is_working(member) || state.cloud.is_running(member) {
        return Err("it is working; stop it or wait before moving it".into());
    }
    if state.cloud.is_moving(member) || cloud::start_under_way(state, member) {
        return Err("it is starting or moving; wait for that to finish".into());
    }
    if state.cloud.machine_root(member).is_some() {
        return Err(
            "it runs on another agent's cloud machine and cannot move independently".into(),
        );
    }
    if let Some(why) = cloud::archive_refusal(state, &[member]) {
        return Err(why);
    }
    match destination {
        PlacementView::Local if state.cloud.runs_here(member).await => {
            cloud::remember_destination(&state.hub, member, destination)?;
            return Ok("already local".into());
        }
        PlacementView::Cloud if ready_in_cloud(state, member) => {
            cloud::remember_destination(&state.hub, member, destination)?;
            return Ok("already in the cloud".into());
        }
        PlacementView::Cloud
            if !state.cloud.is_cloud(member)
                && lock(&state.hub.registry).project_folder(member).is_none() =>
        {
            return Err("it has no project folder to run in the cloud".into());
        }
        _ => {}
    }
    cloud::handle_set_placement(state, &hex, destination).await;
    if state.cloud.hub().is_none() {
        return Err("could not connect to the cloud; see the member's chat".into());
    }
    if let Some(why) = cloud::archive_refusal(state, &[member]) {
        return Err(why);
    }
    // The UI path reports failures in chat. Even an immediately refused
    // move can retain its moving mark until the loop drains Ended::Move.
    Ok("Move requested. Check the member's chat for the outcome.".into())
}

/// What the coordinator hears of a member stopped while it started.
const STOPPED_STARTING: &str = "stopped before its first turn: its start was cancelled and \
     anything it made is let go; your work for it was taken back: assign again to start it afresh";
/// Why a cancelled start's other senders hear it stopped.
const START_CANCELLED: &str = "its start was cancelled by its channel's coordinator";

/// Cancel the start of `member`, whose coordinator took back its work,
/// when nothing else waits for it: no one else's work, nothing queued but
/// what was taken back.
async fn cancel_withdrawn_start(
    state: &mut LoopState<'_>,
    member: AgentId,
) -> Result<String, String> {
    if !cloud::start_under_way(state, member) {
        return Err(inbox::NOT_STARTING.to_string());
    }
    let only_withdrawn = state
        .queued
        .items()
        .into_iter()
        .filter(|(agent, _)| *agent == member)
        .all(|(_, work)| match work {
            crate::event_loop::turns::Work::Prompt { prompt, .. } => {
                inbox::is_withdrawn_work(&state.hub, member, &prompt.text)
            }
            _ => false,
        });
    if !only_withdrawn || inbox::owes_live(&state.hub, member) {
        return Err("It has other work waiting, so its start goes on.".to_string());
    }
    cloud::cancel_start(state, member, START_CANCELLED).await;
    info!(%member, "A coordinator took back a starting member's only work; its start is cancelled");
    Ok("It hadn't started, so its start was cancelled; anything it made is let go.".to_string())
}

/// Archive `member`, its task done. What it owes `by` is taken back
/// first, so its giving up tells `by` nothing; others it owes hear it
/// was archived.
pub(crate) async fn archive(
    state: &mut LoopState<'_>,
    by: AgentId,
    member: AgentId,
) -> Result<String, String> {
    let subtree = lock(&state.hub.registry).subtree(member);
    if let Some(why) = archive_refusal(state, member, &subtree) {
        return Err(why);
    }
    inbox::withdraw(&state.hub, by, member);
    for &id in &subtree {
        state.hub.inbox.take_interrupted(id);
        // A start under way, at whatever step, is cancelled first.
        cloud::cancel_start(state, id, inbox::ARCHIVED).await;
        if state.hub.recovery.release(id).is_some() {
            state.hub.inbox.unpark(id);
        }
        state.hub.coordinated.troubles.cleared(id);
        inbox::give_up_all(&state.hub, id, inbox::ARCHIVED);
    }
    super::archive::archive_subtree(state, member, &subtree)
        .await
        .map_err(|e| format!("it couldn't be archived: {e}"))?;
    super::super::idle_sessions::release_sessions(state, &subtree).await;
    info!(%member, coordinator = %by, "A coordinator archived a member");
    Ok("archived".to_string())
}

/// Why `member`, `subtree` being it and the agents under it, may not be
/// archived now: it isn't idle, or isn't this app's to archive.
fn archive_refusal(state: &LoopState<'_>, member: AgentId, subtree: &[AgentId]) -> Option<String> {
    match lock(&state.hub.registry).find(member).map(|a| a.archived) {
        Some(false) => {}
        Some(true) => return Some("it is archived already".to_string()),
        None => return Some("it isn't an agent here".to_string()),
    }
    let hub = &state.hub;
    if subtree
        .iter()
        .any(|&id| hub.is_working(id) || state.cloud.is_running(id))
    {
        return Some("it is working: `stop` it first, or wait until its turn ends".to_string());
    }
    // A start is cancelled by the archive, and a cancelled one's letting
    // go of its machine goes on by itself.
    let starting = |id: AgentId| cloud::start_under_way(state, id);
    let letting_go = |id: AgentId| cloud::is_letting_go(state, id);
    if subtree
        .iter()
        .any(|&id| state.cloud.is_moving(id) && !starting(id) && !letting_go(id))
    {
        return Some("it is moving between machines; wait until the move ends".to_string());
    }
    if subtree
        .iter()
        .any(|&id| state.queued.len(id) > 0 && !starting(id))
    {
        return Some("work is queued for it: cancel that first, or let it run".to_string());
    }
    cloud::archive_refusal(state, subtree)
}

/// Bring `member` back from the Archive, with its worktrees.
async fn unarchive(state: &mut LoopState<'_>, member: AgentId) -> Result<String, String> {
    let restored = {
        let mut registry = lock(&state.hub.registry);
        match registry.find(member).map(|a| a.archived) {
            Some(true) => registry
                .restore(member)
                .map(|()| registry.subtree(member))
                .map_err(|e| format!("it couldn't be brought back: {e}")),
            Some(false) => Err("it isn't archived".to_string()),
            None => Err("it isn't an agent here".to_string()),
        }
    };
    let subtree = restored?;
    super::worktrees::restore(&state.hub, &subtree).await;
    info!(%member, "A coordinator brought a member back from the Archive");
    Ok("back from the archive, free for work".to_string())
}

/// Stop `member`'s turn, here or on its machine, or its start at whatever
/// step it is. What `by` asked of it is taken back first
/// ([`inbox::take_back`]), so the stopped turn's giving up tells `by`
/// nothing; others it owes hear it stopped.
async fn stop(state: &mut LoopState<'_>, by: AgentId, member: AgentId) -> Result<String, String> {
    if !state.hub.is_running(member) && !state.cloud.is_running(member) {
        if cloud::start_under_way(state, member) {
            state.hub.inbox.set_stopped(member, true);
            inbox::save_now(state).await;
            inbox::take_back(&state.hub, by, member);
            cloud::cancel_start(state, member, START_CANCELLED).await;
            info!(%member, coordinator = %by, "A coordinator stopped a member's start");
            return Ok(STOPPED_STARTING.to_string());
        }
        let why = if state.hub.is_working(member) {
            "its machine is busy outside a turn, which can't be stopped from here"
        } else {
            "it isn't working"
        };
        return Err(why.to_string());
    }
    inbox::take_back(&state.hub, by, member);
    // A call waiting for an answer holds the turn; deny it so the turn
    // sees the cancellation.
    state.hub.inbox.set_stopped(member, true);
    state.queued.drop_all(member);
    inbox::save_now(state).await;
    crate::event_loop::hud::send_queued(state, member).await;
    state.approvals.cancel_agent(member).await;
    if state.cloud.cancel(member) {
        return Ok(
            "stop requested on its machine; its turn has not yet confirmed it stopped".to_string(),
        );
    }
    state.hub.cancel(member);
    if !state.cloud.is_cloud(member) {
        crate::event_loop::os_processes::stop_owned(member)
            .await
            .map_err(|why| format!("stop requested; cleanup failed: {why}"))?;
    }
    info!(%member, coordinator = %by, "A coordinator stopped a member's turn");
    Ok("stopped; your work for it was taken back: assign again to go on".to_string())
}

/// Let `member`'s hold go now, for its coordinator.
async fn retry(state: &mut LoopState<'_>, member: AgentId) -> Result<String, String> {
    retry_held(state, member, recover::Retrier::Coordinator).await?;
    Ok("retried now; you'll hear if it is held again".to_string())
}

/// Let `member`'s hold go now at the ask of `by`, at most once per
/// [`RETRY_EVERY`], the coordinator's retries and the user's counted
/// together. A cloud member's node gets its plan routes again first, its
/// machine's secrets read again, so the turn runs with every account
/// linked. A hold after it is news to the coordinator.
///
/// # Errors
/// Why it wasn't retried: too soon after the last retry, or not held.
pub(crate) async fn retry_held(
    state: &mut LoopState<'_>,
    member: AgentId,
    by: recover::Retrier,
) -> Result<(), String> {
    let now = Instant::now();
    if let Err(wait) = state.hub.coordinated.members.may_retry(member, now) {
        return Err(format!(
            "it was retried less than {} min ago; try again in {} min",
            RETRY_EVERY.as_secs() / 60,
            wait.as_secs().div_ceil(60)
        ));
    }
    if let Some(hub) = state.cloud.hub() {
        hub.fleet().refresh_plans(&member.to_hex());
    }
    if !recover::retry_now_for(state, member, by).await {
        return Err("it isn't held, so nothing waits to be retried".to_string());
    }
    state.hub.coordinated.members.note_retried(member, now);
    state.hub.coordinated.troubles.cleared(member);
    Ok(())
}

/// The user's retry of the held agent `agent_hex`, from its menu: what a
/// coordinator's retry does, its outcome a notice, and a line in the
/// agent's chat when it went on.
pub(crate) async fn handle_retry_agent(state: &mut LoopState<'_>, agent_hex: &str) {
    let Some(agent) = super::handlers::parse_agent(state, agent_hex).await else {
        return;
    };
    let name = lock(&state.hub.registry)
        .find(agent)
        .map_or_else(|| agent_hex.to_string(), |a| a.display_name().into_owned());
    match retry_held(state, agent, recover::Retrier::User).await {
        Ok(()) => {
            AgentUi::new(state.commands.clone(), agent)
                .send(system_message(
                    "Retried at your word: it goes on now.".to_string(),
                ))
                .await;
            show_success(state, format!("Retried {name}")).await;
        }
        Err(why) => show_error(state, format!("Could not retry {name}: {why}")).await,
    }
}

/// Make `fallback` `member`'s own. With zOS, a member held on a plan
/// limit goes on at once.
async fn fallback(
    state: &mut LoopState<'_>,
    member: AgentId,
    fallback: PlanLimitFallback,
) -> Result<String, String> {
    let zos = fallback == PlanLimitFallback::Zos;
    if zos && !zid_signed_in(state) {
        return Err(
            "ZID isn't signed in here, so a plan limit would still stop it: ask the user to \
             sign in with /login"
                .to_string(),
        );
    }
    if let Err(error) = state.hub.choose_plan_fallback(member, fallback) {
        warn!(%member, %error, "Could not keep a member's plan-limit fallback");
    }
    info!(%member, fallback = fallback.as_str(), "A coordinator set a member's plan-limit fallback");
    if !zos {
        return Ok("stops at its Claude plan's limit again".to_string());
    }
    if state.hub.recovery.plan_wait(member).is_some() && recover::retry_now(state, member).await {
        state
            .hub
            .coordinated
            .members
            .note_retried(member, Instant::now());
        return Ok("goes on with zOS credits until its plan resets; retried now".to_string());
    }
    Ok("goes on with zOS credits at its Claude plan's limit, until the plan resets".to_string())
}

/// What a member's chat says its coordinator did, `reason` saying why;
/// `None` for what the app did on its own, which says so itself.
fn chat_line(action: MemberAction, reason: Option<&str>) -> Option<String> {
    let done = match action {
        MemberAction::ArchiveChecked | MemberAction::ArchiveFinished(_) => return None,
        MemberAction::Archive => {
            "archived this member; it is under ARCHIVED in the channel's MEMBERS"
        }
        MemberAction::Unarchive => "brought this member back from the Archive",
        MemberAction::Stop => "requested a stop for this member",
        MemberAction::CancelStart => {
            "took back this member's only work before it started, so its start was cancelled"
        }
        MemberAction::CancelReview => {
            "took back this member's plan, so nothing was built and the member is archived"
        }
        MemberAction::MoveLocal => "requested local placement for this member",
        MemberAction::MoveCloud => "requested cloud placement for this member",
        MemberAction::Retry => "had this member try again now",
        MemberAction::FallbackZos => {
            "let this member go on with zOS credits at its Claude plan's limit, with the \
             user's approval"
        }
        MemberAction::FallbackOff => {
            "ended this member's zOS fallback: a Claude plan limit stops it again"
        }
    };
    Some(match reason {
        Some(reason) => format!("The channel's coordinator {done}. Why: {reason}"),
        None => format!("The channel's coordinator {done}."),
    })
}
