//! Prompts, commands and `/new` for cloud agents.

use super::forward::{chat_reload, forward, title_sink, Titles, TurnEnd, TurnExtras};
use super::*;
use crate::cloud::hub::TurnAsk;
use crate::event_loop::turns::Prompt;
use aura_agent::checkpoint::{Checkpoints, SessionCheckpoint};
use tokio::sync::mpsc;

pub(in crate::event_loop) mod model;
mod queue;
#[cfg(test)]
pub(super) use model::plan_of_model;
pub(super) use model::runs_on_machine;
mod terminal;
pub(in crate::event_loop) use queue::start_queued;
#[cfg(test)]
mod terminal_tests;

/// Why a cloud turn that was cancelled ended: not a failure of its own.
pub(in crate::event_loop) const STOPPED: &str = "it was stopped";

/// Prompts and commands for a cloud agent, or for one being moved.
/// Returns the work when it is for the local kernel after all. Work for
/// a moving agent, or a cloud agent with a turn running, waits in its
/// queue.
pub(in crate::event_loop) async fn submit(
    state: &mut LoopState<'_>,
    agent: AgentId,
    work: Work,
) -> Option<Work> {
    if state.hub.inbox.is_stopped(agent) {
        return None;
    }
    if is_withdrawn(state, agent, &work).await {
        return None;
    }
    if !super::offline::connect_for(state, agent).await {
        return None;
    }
    let work = queue::after_connection(state, agent, work).await?;
    if let Some(root) = state.cloud.machine_root(agent) {
        let note = spawned_on_machine(state, agent, root);
        // A command ends in the terminal it was typed in.
        if matches!(work, Work::Command { .. }) {
            terminal::refuse_command(state, agent, &note).await;
        } else {
            system(state, agent, note).await;
        }
        return None;
    }
    if state.cloud.is_moving(agent) {
        info!(%agent, "Agent is moving between machines; queueing work");
        state.queued.push_back(agent, work);
        crate::event_loop::hud::send_queued(state, agent).await;
        return None;
    }
    if state.cloud.take_stale(agent) {
        state.idle.remove(&agent);
    }
    if !state.cloud.is_cloud(agent) {
        // On a cloud hub every agent is a cloud member, placed before its work.
        if state.hub.claim_for_cloud(agent) || lock(&state.hub.cloud_members).contains(&agent) {
            start_before(state, agent, work).await;
            return None;
        }
        return restore_first(state, agent, work).await;
    }
    let hub = state.cloud.hub()?;
    if let Some(refusal) = foreign_owner(state, &hub, agent) {
        refused(state, agent, refusal).await;
        return None;
    }
    if state.cloud.is_running(agent) {
        info!(%agent, "Cloud agent is busy; queueing work");
        state.queued.push_back(agent, work);
        crate::event_loop::hud::send_queued(state, agent).await;
        return None;
    }
    run(state, hub, agent, work).await;
    None
}

/// `work` for local `agent`, unless its member worktree is checked for a
/// checkpoint to restore first (once each app run): then the work waits
/// in its queue until the restore is done.
async fn restore_first(state: &mut LoopState<'_>, agent: AgentId, work: Work) -> Option<Work> {
    use crate::event_loop::checkpoints::restore::{local_to_restore, restore_local};
    if state.hub.is_running(agent) {
        return Some(work);
    }
    let Some(root) = local_to_restore(&state.hub, agent) else {
        return Some(work);
    };
    super::moving::hold_for_restore(state, agent, async move {
        restore_local(&root, agent).await;
    });
    state.queued.push_back(agent, work);
    crate::event_loop::hud::send_queued(state, agent).await;
    None
}

/// Whether `work` for `agent` is an assignment its coordinator took back
/// before it started: then it is dropped unrun, and its chat says so.
async fn is_withdrawn(state: &LoopState<'_>, agent: AgentId, work: &Work) -> bool {
    let Work::Prompt { prompt, .. } = work else {
        return false;
    };
    if !crate::event_loop::inbox::take_withdrawn(&state.hub, agent, &prompt.text) {
        return false;
    }
    let first = prompt.text.lines().next().unwrap_or_default().to_string();
    system(
        state,
        agent,
        format!("Its coordinator took this back before it started: {first}"),
    )
    .await;
    true
}

/// `work` for `agent`, a member of a channel whose agents run only in the
/// cloud, which has no cloud machine here: none started, its start was
/// lost to a restart, or the cloud isn't connected. It never runs on this
/// computer, in a folder other agents share: its machine is started (or
/// found again) first and the work waits for it, or, when that can't be
/// done, the member fails and whoever assigned it work is told.
async fn start_before(state: &mut LoopState<'_>, agent: AgentId, work: Work) {
    lock(&state.hub.cloud_starts).remove(&agent);
    info!(%agent, "A cloud channel's member has no machine here; starting one before its work");
    // A message the user typed is a retry, whatever failed before.
    let cause = match &work {
        Work::Prompt { prompt, .. } if prompt.mentions => super::StartCause::User,
        _ => super::StartCause::Work,
    };
    if super::start_in_cloud(state, agent, cause).await {
        state.queued.push_back(agent, work);
        crate::event_loop::hud::send_queued(state, agent).await;
    }
}

/// The cloud turned `agent`'s work away, `why`: give up what it owes when
/// nothing else of its answers ([`crate::event_loop::inbox::give_up_unstarted`]),
/// say why in its chat in red, and show its rows as they are now.
pub(in crate::event_loop) async fn refused(state: &LoopState<'_>, agent: AgentId, why: String) {
    crate::event_loop::inbox::give_up_unstarted(state, agent, &why);
    AgentUi::new(state.commands.clone(), agent)
        .send(UiCommand::ShowError(why))
        .await;
    crate::event_loop::agents::send_agent_list(state).await;
}

/// Run `work` on cloud agent `agent`, which has no turn running.
async fn run(state: &mut LoopState<'_>, hub: Arc<CloudHub>, agent: AgentId, work: Work) {
    match work {
        Work::Prompt { prompt, shown } => run_prompt(state, hub, agent, prompt, shown).await,
        Work::Command { command, .. } => terminal::run_command(state, hub, agent, command).await,
        Work::Compact { .. } | Work::Build { .. } => {
            system(state, agent, "Cloud agents summarize and build plans on their own machine; send it as a message instead.").await;
        }
    }
}

/// Show `prompt` in `agent`'s chat `ui` unless it is `shown` already.
async fn show_prompt(ui: &AgentUi, prompt: &Prompt, shown: bool) {
    if !shown {
        let mut message = MessageData::prompt(prompt.text.clone(), prompt.origin.clone());
        message.attachments = prompt.attachments.iter().map(Into::into).collect();
        ui.send(UiCommand::ShowMessage(message)).await;
    }
}

/// `prompt`'s attachments read for `agent`'s node; the chat says which
/// couldn't be.
async fn node_attachments(
    state: &LoopState<'_>,
    agent: AgentId,
    prompt: &Prompt,
) -> Result<Vec<aura_core_protocol::MessageAttachment>, String> {
    if prompt.attachments.is_empty() {
        return Ok(Vec::new());
    }
    let store = crate::event_loop::uploads::store(&state.hub);
    let (wire, failed) = crate::event_loop::uploads::for_node(&store, &prompt.attachments).await;
    if let Some((name, why)) = failed.first() {
        return Err(format!(
            "Attachment {name} was not sent: {why}. Retry the message or reattach the original."
        ));
    }
    crate::event_loop::uploads::authorize_delivery(&store, agent, &prompt.attachments).await?;
    Ok(wire)
}

/// Send `prompt` to cloud agent `agent` as a turn, unless its model's plan
/// is not linked here.
async fn run_prompt(
    state: &mut LoopState<'_>,
    hub: Arc<CloudHub>,
    agent: AgentId,
    prompt: Prompt,
    shown: bool,
) {
    let ui = AgentUi::new(state.commands.clone(), agent);
    // This turn answers what its prompt asks; work assigned as fresh
    // starts on a fresh conversation.
    if crate::event_loop::inbox::take_up(&state.hub, agent, &prompt.text) {
        crate::event_loop::inbox::fresh::fresh_cloud(state, agent).await;
    }
    show_prompt(&ui, &prompt, shown).await;
    let linked = state.auth.linked_plans(&state.auth.owner());
    let ask = match model::request(state, agent, &linked) {
        Ok(ask) => ask,
        Err(note) => {
            refused(state, agent, note).await;
            return;
        }
    };
    let attachments = match node_attachments(state, agent, &prompt).await {
        Ok(wire) => wire,
        Err(reason) => {
            refused(state, agent, reason).await;
            return;
        }
    };
    let (title_model, titles) = turn_titles(state, &hub, agent, &prompt, &linked).await;
    if let Some(peers) = crate::event_loop::inbox::reach_of(&state.hub, agent).await {
        hub.set_reach(agent, peers);
    }
    let extras = prompt_extras(state, agent, &ui, titles, &ask);
    crate::event_loop::factory::hooks::plan_first_in_cloud(state, agent, &prompt).await;
    state.hub.factory_flows.note_prompt(agent, &prompt.text);
    super::board::begin(&state.hub, agent, &prompt).await;
    crate::event_loop::swarm_log::turn_started(&state.hub, agent, &prompt, true);
    let resume_existing = prompt.resumes_existing();
    state
        .cloud
        .shared
        .turn_prompts
        .lock()
        .insert(agent, prompt.clone());
    let text = with_restore_note(agent, prompt.text);
    let ask = TurnAsk {
        resume_existing,
        attachments,
        origin: Some(prompt.origin),
        prompt: text,
        title_model,
        auth_jwt: model_token(state, agent).await,
        ..ask
    };
    start_turn(state, &hub, agent, ui, ask, extras).await;
}

fn prompt_extras(
    state: &LoopState<'_>,
    agent: AgentId,
    ui: &AgentUi,
    titles: Option<Titles>,
    ask: &TurnAsk,
) -> TurnExtras {
    TurnExtras {
        said: String::new(),
        copy_failed: None,
        titles,
        context_limit: ask
            .model
            .as_deref()
            .map(aura_engine::context_window_for_model),
        reload: Some(chat_reload(Arc::clone(&state.hub), ui.clone(), agent)),
        from_record: false,
        waiting: Some(super::forward::WaitingMark {
            hub: Arc::clone(&state.hub),
            agent,
        }),
        cut_short: None,
    }
}

/// `text` for `agent`, after the note that its work was restored on this
/// machine when it was: it hears so first (R3.2).
fn with_restore_note(agent: AgentId, text: String) -> String {
    match crate::event_loop::checkpoints::restore::take_note(agent) {
        Some(note) => format!("{note}\n\n{text}"),
        None => text,
    }
}

/// Start `ask` on cloud agent `agent`'s machine and show it in `ui`'s
/// chat, with `extras`. The agent counts as working until the hub has
/// copied the turn's session here; the loop then settles what the turn
/// was asked from that copy.
async fn start_turn(
    state: &LoopState<'_>,
    hub: &Arc<CloudHub>,
    agent: AgentId,
    ui: AgentUi,
    ask: TurnAsk,
    extras: TurnExtras,
) {
    // What it owes waits on this turn now, not on the user.
    state.hub.inbox.unpark(agent);
    state.hub.standing.started(agent);
    // Stopped from the chat or its PROCESSES row alike.
    let cancel = CancellationToken::new();
    let mut row = crate::event_loop::handlers::turn_summary(
        agent,
        &ask.prompt,
        ask.model.as_deref().unwrap_or_default(),
    );
    row.model.clone_from(&ask.model);
    note_turn(state, agent, row, &cancel).await;
    let rx = hub.run_turn(agent, ask, cancel.clone());
    watch_turn(state, agent, ui, rx, extras, cancel);
}

/// Count `agent` as working on a cloud turn that `cancel` stops, shown
/// in PROCESSES as `row`.
pub(super) async fn note_turn(
    state: &LoopState<'_>,
    agent: AgentId,
    row: ProcessSummary,
    cancel: &CancellationToken,
) {
    state
        .cloud
        .shared
        .running
        .lock()
        .insert(agent, cancel.clone());
    lock(&state.hub.cloud_turns).insert(agent);
    state.hub.status.clear(agent);
    crate::event_loop::agents::send_agent_list(state).await;
    state.processes.start(row, Some(cancel.clone()));
}

/// Show `agent`'s cloud turn in `ui`'s chat as `rx` streams it, with
/// `extras`, until the hub is done with it; then tell the loop how it
/// went.
pub(super) fn watch_turn(
    state: &LoopState<'_>,
    agent: AgentId,
    ui: AgentUi,
    mut rx: mpsc::Receiver<RemoteEvent>,
    mut extras: TurnExtras,
    cancel: CancellationToken,
) {
    let shared = Arc::clone(&state.cloud.shared);
    let processes = Arc::clone(&state.processes);
    let sessions = state.hub.factory.checkpoints.clone();
    let code = super::copy_note::agent_code(state, agent);
    tokio::spawn(async move {
        if extras.from_record {
            extras.show_record().await;
        }
        let end = forward(&ui, &mut rx, &mut extras, &cancel).await;
        let stopped = cancel.is_cancelled();
        processes.finish(
            &crate::event_loop::processes::turn_id(agent),
            end.status(stopped),
        );
        let copied = copied_session(&ui, &mut rx, sessions, agent, &mut extras.copy_failed).await;
        if extras.from_record {
            extras.show_record().await;
        }
        let failure = match end {
            TurnEnd::Failed(why) if stopped => {
                Some(format!("Stop requested, not confirmed: {why}"))
            }
            TurnEnd::Done => None,
            TurnEnd::Failed(why) => Some(why),
        };
        // A turn an earlier run asked for that was cut short carries on;
        // what it owes waits for that turn.
        if let (Some(why), Some(cut)) = (&failure, extras.cut_short.as_ref()) {
            if !stopped {
                info!(%agent, %why, "A followed cloud turn was cut short; asking it to carry on");
                cut.carry_on();
                shared.end_turn(agent, None);
                return;
            }
        }
        // An earlier turn's copy must not settle this one.
        let messages = match extras.copy_failed.take() {
            Some(why) => {
                super::copy_note::report_copy_failed(&ui, &code, &why).await;
                None
            }
            None => copied.map(|checkpoint| checkpoint.messages),
        };
        let said = Some(std::mem::take(&mut extras.said)).filter(|said| !said.trim().is_empty());
        let outcome = TurnOutcome {
            failure,
            messages,
            said,
        };
        shared.end_turn(agent, Some(outcome));
    });
}

/// The session of `agent`'s turn as copied here, with its totals shown
/// in `ui`. The hub copies it before it lets go of `rx`, and says on it
/// when it could not, which is kept in `copy_failed`.
pub(super) async fn copied_session(
    ui: &AgentUi,
    rx: &mut mpsc::Receiver<RemoteEvent>,
    sessions: Option<Checkpoints>,
    agent: AgentId,
    copy_failed: &mut Option<String>,
) -> Option<SessionCheckpoint> {
    while let Some(event) = rx.recv().await {
        if let RemoteEvent::CopyFailed(why) = event {
            *copy_failed = Some(why);
        }
    }
    let sessions = sessions?;
    let copied = tokio::task::spawn_blocking(move || sessions.load_current(agent))
        .await
        .ok()
        .flatten()?;
    ui.send(UiCommand::SetSessionTotals(
        crate::event_loop::hud::session_totals(&copied.usage, copied.started_ms),
    ))
    .await;
    Some(copied)
}

/// The model `agent`'s machine titles its chat with on this turn, if any,
/// and where the title goes.
async fn turn_titles(
    state: &LoopState<'_>,
    hub: &Arc<CloudHub>,
    agent: AgentId,
    prompt: &Prompt,
    linked: &[aura_core_auth::ProviderKind],
) -> (Option<String>, Option<Titles>) {
    // Titled like a local agent: on a typed prompt, while it still
    // has a placeholder name. Its machine makes the call, since only
    // the machine writes the agent's record while it is placed.
    let wants_title = state.hub.titles_turn(agent, prompt.mentions);
    let title_model = wants_title
        .then(|| crate::event_loop::titles::title_model(state.models.classifier_model()))
        .filter(|model| runs_on_machine(model, linked));
    let mut titles = wants_title.then(|| {
        Titles::new(
            title_sink(Arc::clone(&state.hub), Arc::clone(hub), agent),
            &prompt.text,
        )
    });
    if title_model.is_none() {
        if let Some(titles) = titles.as_mut() {
            titles.finish().await;
        }
    }
    (title_model, titles)
}

/// How long the ZID token a cloud turn carries has left at least, so
/// the turn's model calls start on one that holds.
const CLOUD_TOKEN_MARGIN_SECS: i64 = 600;

/// The token `agent`'s machine calls the model gateway with: on a cloud
/// hub, a gateway-only token from aura-api, never a ZID token
/// (`docs/cloud-isolation.md` I7); elsewhere, until the gateway takes
/// those, the ZID session's ([`zid_token`]).
async fn model_token(state: &LoopState<'_>, agent: AgentId) -> Option<String> {
    match crate::hub_access::model_token_for(&agent.to_hex()).await {
        Some(Ok(token)) => Some(token),
        Some(Err(error)) => {
            tracing::warn!(%error, "No gateway token for the cloud turn");
            None
        }
        None => zid_token(state).await,
    }
}

/// The access token of the ZID session signed in here, renewed when it
/// is close to expiry; `None` while signed out or when it can't be had.
async fn zid_token(state: &LoopState<'_>) -> Option<String> {
    match state.auth.zid_access_token(CLOUD_TOKEN_MARGIN_SECS).await {
        Ok(token) => token.map(|token| token.to_string()),
        Err(error) => {
            tracing::warn!(%error, "No ZID token for the cloud turn");
            None
        }
    }
}
