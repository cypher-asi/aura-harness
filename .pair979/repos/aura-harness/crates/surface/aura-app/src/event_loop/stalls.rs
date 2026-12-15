//! The stall sweep: once a minute, find agents that owe answers but have
//! nothing running, moving or queued, and are not waiting on the user,
//! so none sits idle forever while another waits on its report.
//!
//! An agent seen that way on [`RETRY_AFTER`] sweeps in a row is asked
//! once to carry on, with what it owes. Seen that way as many sweeps
//! again, what it owes is given up, telling each sender, and its peers
//! see it as stalled. Queued work left with nothing running is started.
//!
//! # Invariants
//!
//! * An agent the user stopped to carry on (PR #60's parked reports) is
//!   left alone until its next work starts ([`super::inbox::Inbox::park`]).
//! * A member whose plan waits for the user's review (`/plan`) is left
//!   alone: it waits on the user, not on itself.
//! * A sweep never starts work for an agent that is working or moving.

use super::agent_events::AgentUi;
use super::delivery::{deliver, start_next};
use super::notices::Notice;
use super::standing::StuckCommand;
use super::steering::SteerSource;
use super::subagents::lock;
use super::LoopState;
use aura_core_types::AgentId;
use aura_ui::UiCommand;
use std::collections::HashSet;
use std::time::Duration;
use tracing::{info, warn};

/// How often the sweep runs.
pub(super) const SWEEP_EVERY: Duration = Duration::from_secs(60);

/// Sweeps in a row an agent is seen stalled before it is retried, and
/// again before it is given up on.
const RETRY_AFTER: u8 = 2;

/// Why the reports of an agent the sweep gives up on are not coming.
pub(super) const WENT_IDLE: &str =
    "it went idle without finishing, and asking it to carry on did not help";

/// One sweep. Also brings the placed members' reaches up to date.
pub(super) async fn sweep(state: &mut LoopState<'_>) {
    super::cloud::refresh_reach(state).await;
    sweep_commands(state).await;
    let owing = state.hub.inbox.owing();
    let ids: HashSet<AgentId> = owing.iter().map(|(agent, _)| *agent).collect();
    state.hub.standing.keep_strikes(&ids);
    for (agent, asks) in owing {
        if !is_idle(state, agent) || awaits_review(state, agent) {
            state.hub.standing.unstrike(agent);
            continue;
        }
        if state.queued.len(agent) > 0 {
            info!(%agent, "Stall sweep: queued work with nothing running; starting it");
            state.hub.standing.unstrike(agent);
            start_next(state, agent).await;
            continue;
        }
        match state.hub.standing.strike(agent) {
            (count, false) if count >= RETRY_AFTER => retry(state, agent, &asks).await,
            (count, true) if count >= RETRY_AFTER => give_up(state, agent).await,
            _ => {}
        }
    }
}

/// Stop a foreground command that is still running past the timeout it
/// was given. The wait should have returned on its own; one that is
/// still registered next sweep has the turn stopped and its coordinator
/// told, so the work is not left sitting.
async fn sweep_commands(state: &mut LoopState<'_>) {
    let overdue = aura_exec_tools::commands_past_deadline();
    let mut still = HashSet::new();
    for command in overdue {
        let Ok(agent) = AgentId::from_hex(&command.agent_id) else {
            continue;
        };
        still.insert(agent);
        match state.hub.standing.command_stuck(agent, command.key) {
            StuckCommand::Stop => {
                let stopped = aura_exec_tools::stop_commands(&command.agent_id);
                info!(%agent, stopped, "Stall sweep: command past its timeout; stopping it");
            }
            StuckCommand::Escalate => {
                warn!(%agent, "Stall sweep: command still past its timeout; stopping the turn");
                stop_stuck_turn(state, agent).await;
            }
            StuckCommand::Noted => {}
        }
    }
    state.hub.standing.clear_commands_except(&still);
}

/// Cancel `member`'s turn and tell its boss (its lead, else its
/// coordinator) the command would not end. A member with neither is told
/// itself.
async fn stop_stuck_turn(state: &mut LoopState<'_>, member: AgentId) {
    let _ = state.cloud.cancel(member);
    let _ = state.hub.cancel(member);
    let to = super::inbox::member_channel(&state.hub, member).map_or(member, |(_, _, boss)| boss);
    let _ = state
        .hub
        .notices
        .send(stuck_command_notice(to, &member_name(state, member)));
}

/// `member`'s code, or its name, or its id.
fn member_name(state: &LoopState<'_>, member: AgentId) -> String {
    lock(&state.hub.registry).find(member).map_or_else(
        || member.to_hex(),
        |found| found.code.clone().unwrap_or_else(|| found.name.clone()),
    )
}

/// What `to` is told when `name`'s command outlived its timeout.
fn stuck_command_notice(to: AgentId, name: &str) -> Notice {
    let line = format!(
        "{name}'s command ran past its timeout and would not end, so the turn was stopped. \
         Check in and hand the work back if it is still owed."
    );
    Notice {
        to,
        shown: format!("{name}'s command ran past its timeout and would not end."),
        prompt: line,
        inbox: None,
        topic: None,
        urgent: false,
    }
}

/// Whether `agent`'s plan waits for the user's review.
fn awaits_review(state: &LoopState<'_>, agent: AgentId) -> bool {
    state.hub.factory_flows.stage(agent) == Some(super::factory::Stage::Reviewing)
}

/// Whether `agent` has nothing running, moving or starting, and is an
/// agent the sweep may act for.
pub(super) fn is_idle(state: &LoopState<'_>, agent: AgentId) -> bool {
    let live = lock(&state.hub.registry)
        .find(agent)
        .is_some_and(|found| !found.archived && !found.removed);
    live && !state.hub.is_working(agent)
        && !state.cloud.is_running(agent)
        && !state.cloud.is_moving(agent)
        && !state.hub.status.is_starting(agent)
        && !lock(&state.hub.cloud_starts).contains(&agent)
}

/// Ask `agent` once to carry on with what it owes, `asks` (subject and
/// marker each), so its report answers them.
async fn retry(state: &mut LoopState<'_>, agent: AgentId, asks: &[(String, String)]) {
    warn!(%agent, owed = asks.len(), "Stall sweep: idle while owing reports; asking it to carry on");
    state.hub.standing.retried(agent);
    deliver(state, agent, SteerSource::Harness, carry_on(asks), false).await;
}

/// The prompt asking an agent to carry on with `asks`.
pub(super) fn carry_on(asks: &[(String, String)]) -> String {
    let mut text = String::from(
        "You went idle while you still owe these reports, so carry on where you left off:\n",
    );
    for (subject, marker) in asks {
        text.push_str(&format!("- {marker}\"{subject}\"\n"));
    }
    text.push_str(
        "\nFinish that work, then end your turn with your report: it goes back on its own. If \
         you are blocked, end your turn saying what blocks you.",
    );
    text
}

/// Give up what `agent` owes: retrying it did not help. Its chat says why
/// in red, and its rows show it stalled, in red too, from now until its
/// next turn starts.
async fn give_up(state: &LoopState<'_>, agent: AgentId) {
    warn!(%agent, "Stall sweep: still idle after a retry; its reports are given up");
    super::inbox::give_up_all(&state.hub, agent, WENT_IDLE);
    state.hub.status.fail(agent, WENT_IDLE);
    // A failed member's plan or build won't carry on: its next task
    // starts the software factory afresh, as after a failed cloud start.
    super::factory::hooks::give_up_flow(&state.hub, agent).await;
    state.hub.standing.stall(agent);
    AgentUi::new(state.commands.clone(), agent)
        .send(UiCommand::ShowError(stalled_note()))
        .await;
    super::agents::send_agent_list(state).await;
}

/// What a stalled agent's chat says.
pub(super) fn stalled_note() -> String {
    format!("Stalled: {WENT_IDLE}. Its reports were given up.")
}
