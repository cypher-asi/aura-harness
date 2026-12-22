//! After a restart: who carries on, and how. The peers are told first,
//! then each turn the restart cut short is resumed with a prompt that
//! names what it still owes, then every idle agent that owes reports is
//! asked to carry on, and last the restored queues start. Each agent
//! waits for the one before it to load
//! ([`crate::event_loop::restart_pace`]).
//!
//! A cloud turn its machine ran on is not resumed here: the cloud hub
//! marks every turn it asks for and follows the unfinished ones as it
//! comes up, before this runs (`cloud::follow`). Such an agent is running
//! by then, and every step here skips agents that run. So a turn is
//! taken up once, and its report answered once.
//!
//! # Invariants
//!
//! * Only channel members, coordinators and agents that owe reports
//!   resume on their own. Any other agent whose turn the quit cut short
//!   (the user's own chat) is told so in its chat instead: the user may
//!   have quit to stop it.
//! * Agents the user parked stay parked.
//! * A resume prompt names only reports whose message the agent has
//!   seen: one still queued or undelivered starts its own turn, which
//!   answers it.

use super::queue_items::{dropped_images_note, dropped_overlaps_note};
use super::*;
use crate::event_loop::handlers::system_message;
use crate::event_loop::restart_pace::{is_busy, Entry};
use std::collections::HashSet;

/// What a chat says of a turn the quit cut short that doesn't resume on
/// its own.
const CUT_SHORT: &str = "Its turn was cut short when the app quit. Send a message to carry on.";

/// Once the loop has started, the cloud hub up: carry on with what the
/// restart cut short ([`Resume`]), then start the restored queues, one
/// agent at a time ([`crate::event_loop::restart_pace`]).
pub(in crate::event_loop) async fn resume_saved(state: &mut LoopState<'_>, resume: Resume) {
    let Resume {
        queued,
        running,
        images_dropped,
        overlaps_dropped,
    } = resume;
    // Routing between members needs their peers before anything runs.
    crate::event_loop::cloud::refresh_reach(state).await;
    // A remote turn may still be running. Do not consume its durable
    // interruption marker or send another prompt before follow_unfinished.
    let mut schedule = |agent, entry| {
        if crate::event_loop::cloud::submit::waits_for_connection(state, agent)
            || state.cloud.placement_pending(agent)
        {
            state.cloud.deferred.push(entry);
        } else {
            state.hub.restart_pace.push(entry);
        }
    };
    let mut resumed = HashSet::new();
    for (agent, _) in running {
        if resumed.insert(agent) && !is_busy(state, agent) {
            // It stays in the file until it carries on, should the app
            // quit before its turn comes.
            schedule(state, agent, Entry::CutShort(agent));
        } else {
            forget_pending(state, agent);
        }
    }
    let owing: Vec<AgentId> = state
        .hub
        .inbox
        .owing()
        .into_iter()
        .map(|(a, _)| a)
        .collect();
    for agent in owing {
        let waits = state.queued.len(agent) > 0;
        if !waits && resumed.insert(agent) && !is_busy(state, agent) {
            schedule(state, agent, Entry::Owing(agent));
        }
    }
    crate::event_loop::restart_pace::start_next(state).await;
    for (agent, dropped) in images_dropped {
        note(state, agent, dropped_images_note(dropped)).await;
    }
    for (agent, dropped) in overlaps_dropped {
        note(state, agent, dropped_overlaps_note(dropped)).await;
    }
    state.hub.restart_pace.push(Entry::Queues(queued));
    crate::event_loop::restart_pace::start_next(state).await;
}

/// `agent`'s turn the quit cut short is taken up: the file no longer
/// keeps it.
fn forget_pending(state: &LoopState<'_>, agent: AgentId) {
    lock(&state.hub.inbox.saved.pending_resume).retain(|run| run.agent != agent.to_hex());
}

/// Carry on `agent`'s turn the quit cut short ([`Entry::CutShort`]).
/// Busy with work that came since it was queued, it carries on after
/// that work.
pub(in crate::event_loop) async fn start_cut_short(state: &mut LoopState<'_>, agent: AgentId) {
    forget_pending(state, agent);
    resume_turn(state, agent).await;
}

/// Have idle `agent` carry on the reports it owes ([`Entry::Owing`]),
/// unless work that came since it was queued answers them.
pub(in crate::event_loop) async fn start_owing(state: &mut LoopState<'_>, agent: AgentId) {
    let waits = state.queued.len(agent) > 0;
    let owes = state
        .hub
        .inbox
        .owing()
        .iter()
        .any(|(owing, _)| *owing == agent);
    if waits || !owes || is_busy(state, agent) {
        return;
    }
    carry_on(state, agent, false).await;
}

/// The agents whose restored queues start ([`Entry::Queues`]), `queued`
/// first in their order, then any with work sent while cloud startup
/// waited or the agents before them resumed.
pub(in crate::event_loop) fn restored_queues(
    state: &LoopState<'_>,
    mut queued: Vec<AgentId>,
) -> Vec<AgentId> {
    queued.extend(state.queued.items().into_iter().map(|(agent, _)| agent));
    let mut seen = HashSet::new();
    queued.retain(|agent| seen.insert(*agent));
    queued
}

/// `agent`'s turn was under way when the app quit: have it carry on, or
/// say so. A cloud turn its machine still has was taken up already by the
/// cloud hub's own follow ([`crate::cloud::CloudHub::follow_turn`]), as
/// the hub came up: the caller skips agents that run.
async fn resume_turn(state: &mut LoopState<'_>, agent: AgentId) {
    // Parked, or its factory work is queued again and starts it.
    if state.hub.inbox.is_stopped(agent)
        || lock(&state.hub.inbox.state).parked.contains(&agent)
        || state.hub.factory_flows.resumes_after_restart(agent)
    {
        return;
    }
    if resumes_on_its_own(state, agent) {
        carry_on(state, agent, true).await;
    } else {
        note(state, agent, CUT_SHORT.to_string()).await;
    }
}

/// Ask `agent` to carry on, its turn `cut_short` by the restart or not,
/// naming what it still owes.
async fn carry_on(state: &mut LoopState<'_>, agent: AgentId, cut_short: bool) {
    let prompt = resume_prompt_for(state, agent, cut_short);
    info!(%agent, cut_short, "After the restart: asking it to carry on");
    let work = crate::event_loop::turns::Work::Prompt {
        prompt: crate::event_loop::turns::Prompt::restart_resume(format!(
            "{}{prompt}",
            crate::event_loop::steering::SteerSource::Harness.prefix()
        )),
        shown: false,
    };
    crate::event_loop::delivery::submit(state, agent, work).await;
}

/// The prompt asking `agent` to carry on after the restart, naming the
/// reports it owes whose messages it has seen: not those still in its
/// queue or on their way to it.
pub(in crate::event_loop) fn resume_prompt_for(
    state: &LoopState<'_>,
    agent: AgentId,
    cut_short: bool,
) -> String {
    let mut pending: Vec<String> = state
        .queued
        .items()
        .into_iter()
        .filter(|(queued, _)| *queued == agent)
        .filter_map(|(_, work)| match work {
            Work::Prompt { prompt, .. } => Some(prompt.text.clone()),
            _ => None,
        })
        .collect();
    let to = agent.to_hex();
    pending.extend(
        lock(&state.hub.inbox.saved.outbox)
            .iter()
            .filter(|saved| saved.to == to)
            .map(|saved| saved.prompt.clone()),
    );
    let asks: Vec<(String, String)> = state
        .hub
        .inbox
        .owing()
        .into_iter()
        .filter(|(owing, _)| *owing == agent)
        .flat_map(|(_, asks)| asks)
        .filter(|(_, marker)| !pending.iter().any(|text| text.contains(marker)))
        .collect();
    resume_prompt(&asks, cut_short)
}

/// The prompt asking an agent to carry on after the app restarted, its
/// turn `cut_short` or not, owing `asks` (subject and marker each).
pub(super) fn resume_prompt(asks: &[(String, String)], cut_short: bool) -> String {
    let mut text = if cut_short {
        String::from(
            "The app restarted while you were working, which cut your turn short. Carry on where \
             you left off.",
        )
    } else {
        String::from("The app restarted while you still owed reports. Carry on where you left off.")
    };
    if !asks.is_empty() {
        text.push_str("\n\nYou still owe these reports:\n");
        for (subject, marker) in asks {
            text.push_str(&format!("- {marker}\"{subject}\"\n"));
        }
        text.push_str(
            "\nFinish that work, then end your turn with your report: it goes back on its own. If \
             you are blocked, end your turn saying what blocks you.",
        );
    }
    text
}

/// Whether `agent` carries on after a restart without being asked: a
/// channel's member or coordinator, or an agent that owes reports.
fn resumes_on_its_own(state: &LoopState<'_>, agent: AgentId) -> bool {
    lock(&state.hub.channel_members).contains(&agent)
        || crate::event_loop::channels::is_coordinator_agent(&state.hub, agent)
        || state.hub.inbox.owed_by(agent) > 0
}

/// Say `text` in `agent`'s chat.
async fn note(state: &LoopState<'_>, agent: AgentId, text: String) {
    crate::event_loop::agent_events::AgentUi::new(state.commands.clone(), agent)
        .send(system_message(text))
        .await;
}
