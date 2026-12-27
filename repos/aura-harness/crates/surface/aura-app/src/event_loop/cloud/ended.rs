//! A cloud turn or move ending, as the loop hears it ([`Ended`]).

use super::*;
use crate::event_loop::{agents, channels, inbox, swarm_log, turns::Prompt, workflows};

/// Let the agent `ended` names take work again: queue again the notices
/// sent into its turn that the turn didn't take ([`super::steer`]),
/// settle what its turn was asked, as a turn here does, archiving a
/// member whose task the turn finished ([`agents::archive_finished`]),
/// then start what it queued meanwhile where it runs now.
pub(in crate::event_loop) async fn handle_ended(state: &mut LoopState<'_>, ended: Ended) {
    // Its stopped turn or move is over: a coordinator takes mail again.
    let (Ended::Turn(agent, _)
    | Ended::Move(agent)
    | Ended::Returned(agent, _)
    | Ended::Restored(agent)) = &ended;
    // A start that failed ends here too: its machine never loads.
    state.hub.restart_pace.loaded(*agent);
    inbox::always_on::release_after_turn(&state.hub, *agent);
    // A turn, wake or reconnect may have found a machine refused for good.
    if let Some(hub) = state.cloud.hub() {
        Box::pin(super::local_fallback::brought_home(state, &hub)).await;
    }
    if let Ended::Turn(agent, outcome) = &ended {
        let agent = *agent;
        // A followed turn cut short can have no outcome. Release its busy
        // mark before the continuation notice tries to start more work.
        lock(&state.hub.cloud_turns).remove(&agent);
        let prompt = state.cloud.shared.turn_prompts.lock().remove(&agent);
        if state.cloud.shared.fallback_turns.lock().remove(&agent) {
            let needs_resume = outcome.is_some();
            state.cloud.free(ended);
            resume_fallback(state, agent, prompt, needs_resume).await;
            return;
        }
    }
    if let Ended::Restored(agent) = ended {
        // A member's worktree restore held its work: start it now.
        state.cloud.free(ended);
        crate::event_loop::start_next(state, agent).await;
        return;
    }
    settle_ended(state, ended).await;
}

/// Settle the turn whose machine was lost, even when a different agent's
/// completion processed the refusal. A Stop still wins over a replay.
async fn resume_fallback(
    state: &mut LoopState<'_>,
    agent: AgentId,
    prompt: Option<Prompt>,
    needs_resume: bool,
) {
    requeue_unseen(state, agent, None);
    if state.hub.inbox.take_interrupted(agent) || state.hub.inbox.is_stopped(agent) {
        state.hub.inbox.park(agent);
    } else if let Some(prompt) = prompt {
        state.queued.push_front(
            agent,
            Work::Prompt {
                prompt,
                shown: true,
            },
        );
    } else if needs_resume {
        // A cut-short follow sent its own continuation. A /new has no
        // prompt to resume. Only an interrupted handback needs this.
        let prompt = inbox::resume_prompt_for(state, agent, true);
        crate::event_loop::delivery::deliver(
            state,
            agent,
            crate::event_loop::steering::SteerSource::Harness,
            prompt,
            false,
        )
        .await;
        return;
    }
    crate::event_loop::start_next(state, agent).await;
}

/// [`handle_ended`] of a turn or a move.
async fn settle_ended(state: &mut LoopState<'_>, ended: Ended) {
    let turn_ended = matches!(ended, Ended::Turn(..));
    let returned = matches!(&ended, Ended::Returned(_, owner) if *owner == owners::current(state));
    let (agent, outcome) = state.cloud.free(ended);
    if returned {
        super::hub_switch::to_local(state, agent);
    }
    if turn_ended {
        requeue_unseen(state, agent, outcome.as_ref());
        let why = crate::event_loop::checkpoints::Why::TurnEnd;
        crate::event_loop::checkpoints::trigger(&state.hub, agent, why);
    }
    // A new member whose machine didn't start fails: nothing it was sent
    // runs here instead.
    if !turn_ended && super::member_start::settle_start(state, agent).await {
        return;
    }
    let interrupted = turn_ended && state.hub.inbox.take_interrupted(agent);
    if let Some(outcome) = outcome {
        let ok = outcome.failure.is_none();
        if !interrupted && held(state, agent, outcome.failure.as_deref()).await {
            agents::send_agent_list(state).await;
            return;
        }
        swarm_log::cloud_turn_ended(&state.hub, agent, outcome.failure.as_deref(), interrupted);
        super::board::end(&state.hub, agent, Some(&outcome)).await;
        if ok {
            crate::event_loop::recover::model_worked(state, agent).await;
        }
        let messages = outcome.messages.as_deref().unwrap_or_default();
        workflows::cloud_turn_ended(state, agent, outcome.failure.as_deref(), messages);
        let waits = crate::event_loop::factory::hooks::after_cloud_turn(
            state,
            agent,
            crate::event_loop::factory::hooks::TurnState { ok, interrupted },
            messages,
        )
        .await;
        settle(state, agent, outcome, Settle { interrupted, waits }).await;
        agents::archive_finished(state, agent).await;
        agents::send_agent_list(state).await;
    } else if turn_ended {
        swarm_log::turn_ended(&state.hub, agent, "lost", Some("no outcome came back"));
        super::board::end(&state.hub, agent, None).await;
    }
    // The turn may have written or worked through a plan.
    if agent == state.active {
        refresh_machine_plans(state, agent);
    }
    crate::event_loop::start_next(state, agent).await;
}

/// Queue again the notices sent into `agent`'s turn, which ended as
/// `outcome`, that it didn't take, and tell the inbox it ended.
fn requeue_unseen(state: &mut LoopState<'_>, agent: AgentId, outcome: Option<&TurnOutcome>) {
    let messages = outcome.and_then(|outcome| outcome.messages.as_deref());
    super::steer::requeue_unseen(state, agent, messages);
    inbox::turn_ended(&state.hub, agent);
}

/// Whether `agent`'s cloud turn, which failed because of `failure` if at
/// all, is held for the recovery instead of failed: its trouble a pause
/// or a retry may get past. A held turn settles nothing; its queue waits.
async fn held(state: &LoopState<'_>, agent: AgentId, failure: Option<&str>) -> bool {
    let Some(why) = failure.filter(|why| *why != super::submit::STOPPED) else {
        return false;
    };
    let held = match crate::event_loop::recover::Trouble::of_message(why) {
        Some(trouble) => crate::event_loop::recover::hold_turn(state, agent, &trouble).await,
        None => false,
    };
    if held {
        swarm_log::turn_ended(&state.hub, agent, "held", Some(why));
    }
    held
}

/// How a cloud turn's asks are settled.
#[derive(Debug, Clone, Copy)]
struct Settle {
    /// The user stopped the turn to carry on
    interrupted: bool,
    /// The factory's next turn answers for it
    waits: bool,
}

/// Settle what `agent`'s cloud turn was asked, as `outcome` says: post
/// its answers to the channel questions and inbox requests the turn saw,
/// or tell their senders none is coming. A turn the user stopped
/// (`interrupted`) to carry on leaves its inbox requests owed, for the
/// next turn that ends well. A turn of the software factory whose
/// answer `waits` for the turns it adds answers nothing yet.
async fn settle(state: &LoopState<'_>, agent: AgentId, outcome: TurnOutcome, how: Settle) {
    let Settle { interrupted, waits } = how;
    let messages = outcome.messages.as_deref();
    let said = outcome.said.as_deref();
    match (outcome.failure, messages) {
        (None, Some(messages)) => {
            channels::post_replies_from(state, agent, messages).await;
            // A plan turn's answer waits for the turns the factory adds.
            if !waits {
                inbox::answer_turn(&state.hub, agent, messages, said);
            }
        }
        // Without a copy, what the turn was started on is still known,
        // and its reply streamed here: that answers it. The rest waits.
        (None, None) => {
            warn!(%agent, "A cloud turn's conversation was not copied here; answering from its stream");
            if !waits && said.is_some() {
                inbox::answer_turn(&state.hub, agent, &[], said);
            }
        }
        // Once the user stopped the turn, the failure it ends with is that
        // stop, whatever it was doing then.
        (Some(_), messages) if interrupted => {
            channels::drop_unanswered_from(state, agent, messages);
            info!(%agent, "The user stopped the cloud turn; its inbox answers wait for the next one");
            state.hub.inbox.park(agent);
        }
        (Some(why), messages) => {
            if why != super::submit::STOPPED {
                state
                    .hub
                    .status
                    .fail(agent, &format!("Its turn failed: {why}"));
            }
            channels::drop_unanswered_from(state, agent, messages);
            inbox::give_up_seen(&state.hub, agent, messages, &why);
            inbox::give_up_if_archived(&state.hub, agent);
        }
    }
}
