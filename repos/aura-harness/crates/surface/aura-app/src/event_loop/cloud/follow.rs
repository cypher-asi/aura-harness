//! The cloud turns an earlier run of Aura asked for and never saw end:
//! their machines worked on while Aura was closed, or after it crashed.
//! Each is followed to its end as a turn asked from here is, its chat
//! shown from its record as the hub copies it.

use super::forward::{chat_reload, title_sink, Titles, TurnExtras};
use super::submit::{note_turn, watch_turn};
use super::*;
use crate::cloud::hub::TurnMark;
use crate::event_loop::restart_pace::Entry;

/// Said in the chat of a followed turn.
const FOLLOWED: &str = "This turn kept running on its cloud machine while Aura was closed. \
                        Its chat fills in as the machine's work is copied here.";

/// Bring back from the Archive each agent whose machine was asked for a
/// turn no hub saw end, before `hub` starts: the turn may still run
/// there, and the start destroys the machines of agents in the Archive.
pub(in crate::event_loop) async fn bring_back_archived(state: &LoopState<'_>, hub: &CloudHub) {
    for (agent, mark) in hub.unfinished_turns() {
        match crate::event_loop::agents::restore_archived(&state.hub, agent).await {
            Ok(true) => {
                info!(%agent, run = %mark.run_id, "Brought an archived agent back: its machine has a turn under way");
            }
            Ok(false) => {}
            Err(error) => {
                warn!(%agent, %error, "Could not bring back an archived agent whose machine has a turn under way");
            }
        }
    }
}

/// Follow each turn `hub`'s machines were asked for that no hub saw end,
/// the one of the agent on screen first. Each counts as running at once,
/// so no other turn starts on its machine, but its machine is reconnected
/// to one at a time ([`crate::event_loop::restart_pace`]), in the
/// background, waking a sleeping machine to copy the turn ([`CloudHub::follow_turn`]).
pub(super) async fn follow_unfinished(state: &LoopState<'_>, hub: &Arc<CloudHub>) {
    let mut unfinished = hub.unfinished_turns();
    unfinished.sort_by_key(|(agent, _)| *agent != state.active);
    let paced = state.hub.restart_pace.is_paced();
    for (agent, mark) in unfinished {
        if state.cloud.is_running(agent) {
            continue;
        }
        info!(%agent, run = %mark.run_id, "Following a cloud turn that ran on while Aura was closed");
        let cancel = begin_follow(state, agent, &mark).await;
        if paced {
            state.hub.restart_pace.push(Entry::Follow {
                agent,
                mark,
                cancel,
            });
        } else {
            follow(state, hub, agent, mark, cancel).await;
        }
    }
}

/// Count `agent` as working on its turn `mark`: it shows in PROCESSES
/// and can be stopped as a turn started here can. Returns what stops it.
async fn begin_follow(state: &LoopState<'_>, agent: AgentId, mark: &TurnMark) -> CancellationToken {
    let cancel = CancellationToken::new();
    let model = mark.model.as_deref().unwrap_or_default();
    let mut row = crate::event_loop::handlers::turn_summary(agent, &mark.label, model);
    row.model.clone_from(&mark.model);
    row.started_ms = mark.started_ms;
    note_turn(state, agent, row, &cancel).await;
    cancel
}

/// Follow `agent`'s turn `mark`, its turn in the restart's queue come
/// ([`Entry::Follow`]). With no hub left to follow it on, its turn ends.
pub(in crate::event_loop) async fn start_followed(
    state: &LoopState<'_>,
    agent: AgentId,
    mark: TurnMark,
    cancel: CancellationToken,
) {
    match state.cloud.hub() {
        Some(hub) => follow(state, &hub, agent, mark, cancel).await,
        None => state.cloud.shared.end_turn(agent, None),
    }
}

/// Follow `agent`'s turn `mark`, counted as working ([`begin_follow`]):
/// its chat fills in from its machine, and what it was asked settles
/// when it ends.
async fn follow(
    state: &LoopState<'_>,
    hub: &Arc<CloudHub>,
    agent: AgentId,
    mark: TurnMark,
    cancel: CancellationToken,
) {
    let ui = AgentUi::new(state.commands.clone(), agent);
    // Its machine sends the title again as the run's history replays.
    let titles = (mark.titled && state.hub.titles_turn(agent, true)).then(|| {
        Titles::new(
            title_sink(Arc::clone(&state.hub), Arc::clone(hub), agent),
            &mark.label,
        )
    });
    let extras = TurnExtras {
        said: String::new(),
        copy_failed: None,
        titles,
        context_limit: mark
            .model
            .as_deref()
            .map(aura_engine::context_window_for_model),
        reload: Some(chat_reload(Arc::clone(&state.hub), ui.clone(), agent)),
        from_record: true,
        // Its row says it reconnects, as its chat does, until it does.
        waiting: Some(super::forward::WaitingMark {
            hub: Arc::clone(&state.hub),
            agent,
        }),
        cut_short: Some(super::forward::CutShort {
            notices: state.hub.notices.clone(),
            agent,
            resume: crate::event_loop::inbox::resume_prompt_for(state, agent, true),
        }),
    };
    ui.send(UiCommand::ShowMessage(MessageData::new(
        MessageRole::System,
        FOLLOWED,
    )))
    .await;
    if state.hub.inbox.is_stopped(agent) {
        cancel.cancel();
    }
    let rx = hub.follow_turn(agent, mark, cancel.clone());
    watch_turn(state, agent, ui, rx, extras, cancel);
}

/// [`follow`] of `agent`'s turn, its events coming from `rx` instead of
/// its machine, with `resume` as its carry-on prompt.
#[cfg(test)]
pub(in crate::event_loop) async fn follow_events(
    state: &LoopState<'_>,
    agent: AgentId,
    rx: tokio::sync::mpsc::Receiver<RemoteEvent>,
    resume: String,
) {
    let cancel = CancellationToken::new();
    let row = crate::event_loop::handlers::turn_summary(agent, "Followed turn", "");
    note_turn(state, agent, row, &cancel).await;
    let ui = AgentUi::new(state.commands.clone(), agent);
    let extras = TurnExtras {
        from_record: true,
        cut_short: Some(super::forward::CutShort {
            notices: state.hub.notices.clone(),
            agent,
            resume,
        }),
        ..TurnExtras::default()
    };
    watch_turn(state, agent, ui, rx, extras, cancel);
}

/// Note `agent` as having a cloud turn under way, as a turn started from
/// here or followed does, so a save keeps it as running.
#[cfg(test)]
pub(in crate::event_loop) fn mark_running(state: &LoopState<'_>, agent: AgentId, on: bool) {
    let mut running = state.cloud.shared.running.lock();
    if on {
        running.insert(agent, CancellationToken::new());
    } else {
        running.remove(&agent);
    }
}

/// [`mark_running`] on, with its turn started from here on `prompt`.
#[cfg(test)]
pub(in crate::event_loop) fn mark_running_on(
    state: &LoopState<'_>,
    agent: AgentId,
    prompt: crate::event_loop::turns::Prompt,
) {
    mark_running(state, agent, true);
    state.cloud.shared.turn_prompts.lock().insert(agent, prompt);
}

/// A live cloud turn of `agent`, as one asked from here streams: its
/// events come from `rx` instead of its machine (the load harness).
#[cfg(test)]
pub(in crate::event_loop) async fn stream_events(
    state: &LoopState<'_>,
    agent: AgentId,
    rx: tokio::sync::mpsc::Receiver<RemoteEvent>,
) {
    let cancel = CancellationToken::new();
    let row = crate::event_loop::handlers::turn_summary(agent, "Streamed turn", "");
    note_turn(state, agent, row, &cancel).await;
    let ui = AgentUi::new(state.commands.clone(), agent);
    let extras = TurnExtras {
        said: String::new(),
        copy_failed: None,
        reload: Some(super::forward::chat_reload(
            Arc::clone(&state.hub),
            ui.clone(),
            agent,
        )),
        waiting: Some(super::forward::WaitingMark {
            hub: Arc::clone(&state.hub),
            agent,
        }),
        ..TurnExtras::default()
    };
    watch_turn(state, agent, ui, rx, extras, cancel);
}
