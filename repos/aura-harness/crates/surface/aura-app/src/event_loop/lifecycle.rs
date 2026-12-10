//! Work and background commands ending, and the loop shutting down.

use super::agent_events::AgentUi;
use super::delivery::{prompt_work, start_next};
use super::start_work::local_model_unavailable;
use super::turns::WorkDone;
use super::{agents, channels, inbox, notices, processes, LoopState, SHUTDOWN_GRACE};
use aura_core_types::{AgentId, Transaction};
use aura_ui::events::{PowerProgress, PowerStop, ProcessStatus, StopStage};
use aura_ui::UiCommand;
use tokio::sync::mpsc;
use tracing::{info, warn};

/// Cancel every agent's work and give it a moment to record how it ended.
/// Returns how many had not ended when the grace ran out.
pub(super) async fn shut_down(
    state: &mut LoopState<'_>,
    done_rx: &mut mpsc::Receiver<WorkDone>,
) -> usize {
    shut_down_within(state, done_rx, SHUTDOWN_GRACE, None).await
}

/// Cancel every agent's work and wait up to `grace` for it to record
/// how it ended. With `progress`, the UI is told how many turns are
/// still ending as each ends (`UiCommand::PowerProgress`). Returns how
/// many had not ended when the grace ran out.
pub(super) async fn shut_down_within(
    state: &mut LoopState<'_>,
    done_rx: &mut mpsc::Receiver<WorkDone>,
    grace: std::time::Duration,
    progress: Option<PowerStop>,
) -> usize {
    info!(
        in_flight = state.in_flight,
        "Shutting down; cancelling agent work"
    );
    let started = tokio::time::Instant::now();
    let deadline = started + grace;
    // Alongside the turns, within the same grace: a merge run cut off by
    // the quit waits again uncharged rather than counting as a crash.
    let queues = tokio::spawn(super::factory::service::stop_processors(deadline));
    state.queued.clear();
    state.approvals.cancel_all();
    state.hub.cancel_all();
    // A command a turn runs in the foreground ends only when it exits,
    // and its blocking thread holds the runtime's teardown until then.
    let commands = kill_commands(state);
    report_stopping(state, progress).await;
    while state.in_flight > 0 {
        match tokio::time::timeout_at(deadline, done_rx.recv()).await {
            Ok(Some(_)) => {
                state.in_flight -= 1;
                report_stopping(state, progress).await;
            }
            Ok(None) | Err(_) => {
                warn!(
                    in_flight = state.in_flight,
                    "Quitting before every agent stopped"
                );
                break;
            }
        }
    }
    // It ends by the deadline on its own.
    if let Err(error) = queues.await {
        warn!(%error, "Stopping the merge queue processors failed");
    }
    stop_foreground_commands(state, commands).await;
    info!(
        in_flight = state.in_flight,
        elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        "Agent work shut down"
    );
    state.in_flight
}

/// Kill the foreground commands of every agent at work, off the loop.
fn kill_commands(state: &LoopState<'_>) -> tokio::task::JoinHandle<usize> {
    let agents = state.hub.running_ids();
    tokio::task::spawn_blocking(move || {
        agents
            .iter()
            .map(|agent| aura_exec_tools::kill_commands(&agent.to_hex()))
            .sum()
    })
}

/// Wait for the kills `first` made, then kill whatever the turns still
/// at work started meanwhile. Never cut off: no command may outlive the
/// app.
async fn stop_foreground_commands(state: &LoopState<'_>, first: tokio::task::JoinHandle<usize>) {
    let mut killed = first.await.unwrap_or(0);
    killed += kill_commands(state).await.unwrap_or(0);
    if killed > 0 {
        info!(killed, "Killed the commands agents were running");
    }
}

/// Tell the UI how many turns a power stop still waits for.
async fn report_stopping(state: &LoopState<'_>, progress: Option<PowerStop>) {
    let Some(stop) = progress else {
        return;
    };
    let stage = StopStage::Stopping {
        running: state.in_flight,
    };
    let _ = state
        .commands
        .send(UiCommand::PowerProgress(PowerProgress { stop, stage }))
        .await;
}

/// A background command ended: record it for the agent that started it,
/// and tell the agent.
pub(super) async fn handle_completion(state: &mut LoopState<'_>, completion_tx: Transaction) {
    info!(
        hash = %completion_tx.hash,
        tx_type = ?completion_tx.tx_type,
        "Processing async process completion"
    );
    let notice = notices::completion_notice(&state.processes, &completion_tx);
    record_completion(state, completion_tx).await;
    if let Some(notice) = notice {
        notices::handle_notice(state, notice).await;
    }
}

/// Write a process completion to the record of the agent that started it.
pub(super) async fn record_completion(state: &mut LoopState<'_>, completion_tx: Transaction) {
    let agent_id = completion_tx.agent_id;
    let Some(kernel) = state.kernel_for(agent_id) else {
        warn!(%agent_id, "Process completion for an agent with no open kernel");
        return;
    };
    // The kernels' record observer shows the entry.
    if notices::record_completion(&kernel, &completion_tx).await {
        if agent_id == state.active {
            let _ = state
                .commands
                .send(UiCommand::SetStatus("Process completed".to_string()))
                .await;
        } else {
            agents::send_agent_list(state).await;
        }
    }
}

/// Take back the session of work that ended, report a failure, and start
/// what was waiting for the agent: first any messages sent into the turn
/// too late for the model to see, then the queue. A channel member whose
/// task the turn finished is archived first ([`agents::archive_finished`]).
pub(super) async fn handle_work_done(state: &mut LoopState<'_>, done: WorkDone) {
    let WorkDone {
        agent_id,
        session,
        failure,
        unseen,
        refused_models,
        health,
    } = done;
    state.hub.restart_pace.loaded(agent_id);
    inbox::turn_ended(&state.hub, agent_id);
    inbox::always_on::release_after_turn(&state.hub, agent_id);
    super::checkpoints::trigger(&state.hub, agent_id, super::checkpoints::Why::TurnEnd);
    drop_refused_models(state, &refused_models).await;
    if !unseen.is_empty() {
        for (source, text) in unseen.into_iter().rev() {
            // A user message sent mid-turn is already in the chat.
            state
                .queued
                .push_front(agent_id, prompt_work(source, text, true));
        }
    }
    state.in_flight = state.in_flight.saturating_sub(1);
    let parked = session.is_some();
    if let Some(session) = session {
        state.idle.insert(agent_id, session);
    }
    super::workflows::node_turn_ended(state, agent_id, failure.as_deref());
    let held = finish_turn(state, agent_id, failure.as_deref(), &health).await;
    if parked {
        super::idle_sessions::left_idle(state, agent_id).await;
    }
    if health.model_worked {
        super::recover::model_worked(state, agent_id).await;
    }

    // A held turn's chat says why it waits instead.
    if let Some(problem) = failure.filter(|_| !held) {
        let ui = AgentUi::new(state.commands.clone(), agent_id);
        if !local_model_unavailable(state, &ui).await {
            ui.send(UiCommand::ShowError(problem)).await;
            ui.send(UiCommand::Complete).await;
        }
    }

    state.park_finished_spawns().await;
    agents::archive_finished(state, agent_id).await;
    start_next(state, agent_id).await;
    agents::send_agent_list(state).await;
}

/// Take the `refused` models, whose route refused the user's sign-in or
/// plan, off the picker.
async fn drop_refused_models(state: &mut LoopState<'_>, refused: &[String]) {
    if refused.is_empty() {
        return;
    }
    for model in refused {
        state.models.drop_model(model);
    }
    let _ = state.commands.send(state.models.ui_command()).await;
}

/// Whether `agent_id`'s turn, which went as `health` says, is held for the
/// recovery: its trouble one a pause or a retry may get past. A held turn
/// ends failed in the Processes tab and settles nothing.
async fn held(
    state: &mut LoopState<'_>,
    agent_id: AgentId,
    health: &super::recover::TurnHealth,
) -> bool {
    let Some(trouble) = &health.trouble else {
        return false;
    };
    if !super::recover::hold_turn(state, agent_id, trouble).await {
        return false;
    }
    state
        .processes
        .finish(&processes::turn_id(agent_id), ProcessStatus::Failed);
    let why = health.llm_error.as_deref();
    super::swarm_log::turn_ended(&state.hub, agent_id, "held", why);
    true
}

/// How the Processes tab shows a turn that `failed` or was `cancelled`.
const fn turn_status(failed: bool, cancelled: bool) -> ProcessStatus {
    if failed {
        ProcessStatus::Failed
    } else if cancelled {
        ProcessStatus::Killed
    } else {
        ProcessStatus::Exited
    }
}

/// Mark the turn of `agent_id`, which ended with `failure` if any, ended
/// in the Processes tab, and settle its channel replies and what it owed
/// through its inbox. A turn the user stopped to carry on leaves what it
/// owes through its inbox for the next turn that ends well. A turn whose
/// trouble a pause or a retry may get past (`health`) is held instead,
/// all it owes kept; returns whether it was.
async fn finish_turn(
    state: &mut LoopState<'_>,
    agent_id: AgentId,
    failure: Option<&str>,
    health: &super::recover::TurnHealth,
) -> bool {
    let cancelled = state.hub.stop_running(agent_id);
    let interrupted = state.hub.inbox.take_interrupted(agent_id) && cancelled;
    if !cancelled && held(state, agent_id, health).await {
        return true;
    }
    // A model error no pause or retry got past fails a turn that owes a
    // report: its sender hears why, not what the turn wrote before it.
    let owes = state.hub.inbox.owed_by(agent_id) > 0;
    let errored = health.llm_error.as_deref().filter(|_| owes && !cancelled);
    let failure = failure.or(errored);
    let failed = failure.is_some();
    if let Some(why) = failure {
        state
            .hub
            .status
            .fail(agent_id, &format!("Its turn failed: {why}"));
    }
    state.processes.finish(
        &processes::turn_id(agent_id),
        turn_status(failed, cancelled),
    );
    let ok = !failed && !cancelled;
    let outcome = super::swarm_log::outcome(failed, interrupted, cancelled);
    super::swarm_log::turn_ended(&state.hub, agent_id, outcome, failure);
    // A plan turn's answer waits for the build the factory starts next.
    let how = super::factory::hooks::TurnState {
        ok,
        interrupted: interrupted && !failed,
    };
    let waits = super::factory::hooks::after_local_turn(state, agent_id, how).await;
    if ok {
        channels::post_replies(state, agent_id).await;
        if !waits {
            inbox::answer(state, agent_id);
        }
    } else {
        channels::drop_unanswered(state, agent_id);
        if interrupted && !failed {
            info!(%agent_id, "The user stopped the turn; its inbox answers wait for the next one");
            state.hub.inbox.park(agent_id);
        } else {
            inbox::give_up(state, agent_id, failure.unwrap_or("it was stopped"));
            inbox::give_up_if_archived(&state.hub, agent_id);
        }
    }
    false
}
