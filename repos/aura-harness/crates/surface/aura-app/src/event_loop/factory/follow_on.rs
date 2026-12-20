//! Where an assignment leaves its member's flow, as it is delivered and
//! as the turn that takes it up starts.
//!
//! An assignment used to reset its member's flow the moment it arrived,
//! whatever the member was doing. One delivered while a build ran dropped
//! the build's ship step, and the turn that took it up planned again, in
//! plan mode, on top of built and uncommitted work the member could then
//! neither commit nor ship.
//!
//! # Invariants
//!
//! * Delivery never moves a member that builds or ships. A new task that
//!   arrives then is handed out as its own turn starts, once the work
//!   before it has had its turns.
//! * Work that follows on from what a member did
//!   ([`Carried::FollowOn`]) never plans first on its own: its turn
//!   starts in the mode the member builds in, whatever earlier turns left
//!   behind. Only a task still to be planned takes it in, as part of what
//!   it plans, and a plan waiting for the user's review is revised by it:
//!   only the user starts that build. The member plans the work after
//!   all when it judges so (`enter_plan_mode`).
//! * An assignment is settled by the first turn that takes it up, and by
//!   no later one ([`Carried::Started`]).
//! * An archived member keeps no task that was still to be planned and
//!   is not left in plan mode, so one brought back starts as its next
//!   work says. A plan waiting for the user's review stays: proceeding
//!   brings its member back.

use super::flow::Stage;
use super::hooks;
use crate::event_loop::agents::AgentSession;
use crate::event_loop::inbox::{self, Carried};
use crate::event_loop::subagents::AgentHub;
use crate::event_loop::turns::Prompt;
use crate::event_loop::{modes, LoopState};
use aura_core_types::AgentId;
use aura_ui::PermissionMode;
use tracing::info;

/// The assignment `prompt` reached `agent`, a member that takes tasks: a
/// new task is handed out, to plan first once its work starts, unless the
/// member builds or ships; work that follows on waits for its turn.
pub(super) fn delivered(hub: &AgentHub, agent: AgentId, prompt: &str) {
    let flows = &hub.factory_flows;
    let builds = matches!(flows.stage(agent), Some(Stage::Building | Stage::Shipping));
    match inbox::carried(hub, agent, prompt) {
        Some(Carried::FollowOn | Carried::Started) => {}
        // One the inbox doesn't know is a task as it always was.
        Some(Carried::NewTask) | None if builds => {
            info!(%agent, "Software factory: the task waits for the build under way");
        }
        Some(Carried::NewTask) | None => {
            info!(%agent, "Software factory: the task starts with a plan");
            flows.hand_out(agent);
        }
    }
}

/// A turn of `agent` starts on `prompt`: settle the flow for the
/// assignments it takes up. Returns whether the turn builds work that
/// follows on, so it runs out of plan mode.
fn settle(hub: &AgentHub, agent: AgentId, prompt: &Prompt) -> bool {
    if !hooks::takes_tasks(hub, agent) {
        return false;
    }
    let flows = &hub.factory_flows;
    match inbox::carried(hub, agent, &prompt.text) {
        Some(Carried::NewTask) => {
            let waits = matches!(flows.stage(agent), Some(Stage::Assigned | Stage::Planning));
            if !waits {
                info!(%agent, "Software factory: the task starts with a plan");
                flows.hand_out(agent);
            }
            false
        }
        Some(Carried::FollowOn) => {
            let builds = flows.build_on(agent);
            info!(%agent, builds, "Software factory: work that follows on starts");
            builds
        }
        Some(Carried::Started) | None => false,
    }
}

/// Before the flow plans a local turn of `session` on `prompt`
/// ([`hooks::plan_first`]): [`settle`] it, and take a member that builds
/// work that follows on out of plan mode.
pub(super) async fn starting_local(state: &LoopState<'_>, session: &AgentSession, prompt: &Prompt) {
    let agent = session.agent_id();
    if settle(&state.hub, agent, prompt) && state.hub.mode_of(agent) == PermissionMode::Plan {
        let mode = state.hub.build_mode(agent);
        modes::switch_mode(state, agent, &session.kernel, mode).await;
    }
}

/// [`starting_local`] for a turn on `agent`'s cloud machine, before the
/// turn takes its assignments up.
pub(in crate::event_loop) async fn starting_cloud(
    state: &LoopState<'_>,
    agent: AgentId,
    prompt: &Prompt,
) {
    if settle(&state.hub, agent, prompt) {
        modes::leave_plan_mode_of(&state.hub, agent).await;
    }
}

/// `agent` was archived: a task of its still to be planned goes, and
/// plan mode with it. A plan waiting for review, and a build under way,
/// are left as they are.
pub(crate) async fn archived(hub: &AgentHub, agent: AgentId) {
    match hub.factory_flows.stage(agent) {
        Some(Stage::Assigned | Stage::Planning) => hooks::give_up_flow(hub, agent).await,
        Some(Stage::Reviewing | Stage::Building | Stage::Shipping) => {}
        None => {
            modes::leave_plan_mode_of(hub, agent).await;
        }
    }
}
