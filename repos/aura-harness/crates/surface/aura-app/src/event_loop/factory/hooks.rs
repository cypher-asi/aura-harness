//! Where the event loop applies the software factory's flow
//! ([`super::flow`]) to a channel member's turns, local or cloud, and what
//! the member's chat says of it.
//!
//! Shipping always goes through the agent's own kernel: the hub never runs
//! git for it, it asks the agent to call `git_ship` ([`SHIP_PROMPT`]).

use super::flow::{Next, Planning, TurnEnd};
use super::observe::{self, ObservedPush};
use super::plan_row;
use super::turn;
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::agents::AgentSession;
use crate::event_loop::handlers::system_message;
use crate::event_loop::subagents::{lock, AgentHub};
use crate::event_loop::turns::{Prompt, Request, Work};
use crate::event_loop::{channels, inbox, modes, plan_mode, LoopState, Permissions};
use aura_context_prompts::model_messages::build_plan::build_plan_prompt_on_machine;
use aura_core_types::AgentId;
use aura_model::Message;
use aura_ui::{PermissionMode, UiCommand};
use std::path::Path;
use std::sync::Arc;
use tracing::info;

/// What an agent is told once it built its plan without shipping.
pub(crate) const SHIP_PROMPT: &str = "Your plan is built. Ship it now: call git_ship with a \
    short commit message. It commits every change, pulls the merge queue's target branch, pushes \
    your branch and puts it in the merge queue. Then end your turn with your report.";

/// What a cloud agent is told instead when its machine's node offers no
/// `git_ship`: an aura from before the merge queue. The hub updates such
/// a node before a turn when it can; until then its commit and ship
/// tools are off (`aura_engine_cloud::hub::COMMIT_TOOLS`), since an old
/// aura can commit the hub's seeded files. So it doesn't ship: its work
/// waits, uncommitted, for the update.
pub(crate) const FALLBACK_SHIP_PROMPT: &str = "Your plan is built, but your machine runs an \
    older aura than the hub, so its commit and ship tools are off and you can't ship from it yet. \
    Leave your changes uncommitted and don't commit or push by other means. The hub updates the \
    machine before a later turn and asks you to ship then. End your turn with your report, and \
    say that the work waits for the update.";

/// The ship prompt for an agent whose node offers `git_ship` or not.
#[must_use]
pub(crate) const fn ship_prompt(offers_ship: bool) -> &'static str {
    if offers_ship {
        SHIP_PROMPT
    } else {
        FALLBACK_SHIP_PROMPT
    }
}

/// What a cloud member's chat says as the build of the plan it wrote
/// starts.
pub(crate) const BUILDING_PLAN: &str = "Plan written: building it now.";

/// The assignment `prompt` reached `agent` through its inbox: a channel
/// member plans a new task first, once its work starts, and is archived
/// once it is done; work that follows on builds
/// ([`super::follow_on::delivered`]).
pub(crate) fn on_assignment(state: &LoopState<'_>, agent: AgentId, prompt: &str) {
    if takes_tasks(&state.hub, agent) {
        super::follow_on::delivered(&state.hub, agent, prompt);
    }
}

/// Whether `agent` is a channel member that works on tasks: any member
/// but the coordinator, which hands them out.
pub(crate) fn takes_tasks(hub: &AgentHub, agent: AgentId) -> bool {
    if !lock(&hub.channel_members).contains(&agent) {
        return false;
    }
    let definition = lock(&hub.registry)
        .find(agent)
        .and_then(|found| found.definition.clone());
    !channels::runs_members(definition.as_deref())
}

/// Whether `prompt` is a new task the user typed into the chat of
/// `agent`, a member that takes tasks, outside the flow: it plans first,
/// as an assignment does. A member the user switched to plan mode waits
/// for "implement" or `/build` instead, and a message from the
/// coordinator's chat, or one asking to build, is no task.
fn typed_task(hub: &AgentHub, agent: AgentId, prompt: &Prompt) -> bool {
    prompt.mentions
        && prompt.request == Request::New
        && !channels::is_relayed(&prompt.text)
        && !plan_mode::is_build_phrase(&prompt.text)
        && hub.factory_flows.stage(agent).is_none()
        && hub.mode_of(agent) != PermissionMode::Plan
        && takes_tasks(hub, agent)
}

/// Whether `prompt` asks to build: the factory's own build, `/build`, or
/// a message the user typed that is only "implement", "build it" and the
/// like ([`plan_mode::is_build_phrase`]).
fn asks_to_build(prompt: &Prompt) -> bool {
    prompt.request == Request::Build
        || (prompt.mentions
            && prompt.attachments.is_empty()
            && plan_mode::is_build_phrase(&prompt.text))
}

/// How `agent`'s turn for `prompt` plans its task, if it does
/// ([`super::Flows::begin`]). Switching the agent out of plan mode while
/// its task plans takes the task over: it leaves the flow, and the turn
/// runs as asked. Asked to build, the task goes on to its build with no
/// plan written: implementation starts, planning is over, and the build
/// is shipped and reported as a planned one is.
fn begin(hub: &AgentHub, agent: AgentId, prompt: &Prompt) -> Option<Planning> {
    if asks_to_build(prompt) && hub.factory_flows.build_unplanned(agent) {
        info!(%agent, "Software factory: asked to build while planning; building");
        return None;
    }
    let planning = hub.factory_flows.begin(agent)?;
    if planning == Planning::GoesOn && hub.mode_of(agent) != PermissionMode::Plan {
        info!(%agent, "Software factory: out of plan mode, the task leaves the flow");
        hub.factory_flows.leave(agent);
        return None;
    }
    Some(planning)
}

/// Before a local `prompt` of `session`: the assignments it takes up are
/// settled ([`super::follow_on`]), and a task typed into its chat
/// ([`typed_task`]) enters the flow, unless it carries on with the plan
/// still open ([`plan_mode::continue_open_plan`]). When its task plans,
/// the turn works in plan mode, which its chat shows; the plan it writes
/// shows as a card of its own, so no note says the planning started.
/// Returns whether this turn plans.
pub(in crate::event_loop) async fn plan_first(
    state: &LoopState<'_>,
    session: &AgentSession,
    prompt: &Prompt,
) -> bool {
    let agent = session.agent_id();
    super::follow_on::starting_local(state, session, prompt).await;
    if typed_task(&state.hub, agent, prompt) && !has_open_plan(session) {
        info!(%agent, "Software factory: the typed task starts with a plan");
        state.hub.factory_flows.assign(agent);
    }
    let Some(planning) = begin(&state.hub, agent, prompt) else {
        // Asked to build in plan mode: the turn builds, out of it. With
        // a plan open the build starts it ([`plan_mode::start_build`]).
        if asks_to_build(prompt)
            && state.hub.mode_of(agent) == PermissionMode::Plan
            && !has_open_plan(session)
        {
            let mode = state.hub.build_mode(agent);
            modes::switch_mode(state, agent, &session.kernel, mode).await;
        }
        return false;
    };
    if planning == Planning::Starts && state.hub.mode_of(agent) != PermissionMode::Plan {
        modes::enter_plan_mode(state, agent, &session.kernel, "").await;
    }
    true
}

/// Whether `session` has a plan still open, which what the user types
/// carries on with.
fn has_open_plan(session: &AgentSession) -> bool {
    let workspace = session.kernel.agent_workspace();
    plan_mode::open_plan(&workspace, session.active_plan.as_deref()).is_some()
}

/// Before a cloud turn of `agent` for `prompt`: as [`plan_first`], with
/// plan mode set on the hub, which the machine gets as its plan-mode
/// prompt, and shown in the chat. Its plans are on its machine, so no
/// open plan keeps a typed task from planning.
pub(in crate::event_loop) async fn plan_first_in_cloud(
    state: &LoopState<'_>,
    agent: AgentId,
    prompt: &Prompt,
) {
    let hub = &state.hub;
    if typed_task(hub, agent, prompt) {
        info!(%agent, "Software factory: the typed task starts with a plan");
        hub.factory_flows.assign(agent);
    }
    match begin(hub, agent, prompt) {
        Some(Planning::Starts) => {}
        // A cloud agent's plan is on its machine: asked to build, the
        // turn builds, out of plan mode.
        None if asks_to_build(prompt) => {
            modes::leave_plan_mode_of(hub, agent).await;
            return;
        }
        _ => return,
    }
    if hub.mode_of(agent) != PermissionMode::Plan {
        let approval = hub.permissions_of(agent).approval;
        hub.set_permissions(agent, Permissions::new(PermissionMode::Plan, approval));
    }
    let ui = AgentUi::new(state.commands.clone(), agent);
    ui.send(UiCommand::SetMode(PermissionMode::Plan)).await;
}

/// `agent`'s factory work was given up (its start failed, it stalled):
/// the flow ends, and so does the plan mode its planning stage put it
/// in, so a member that won't plan again isn't left in plan mode.
pub(crate) async fn give_up_flow(hub: &AgentHub, agent: AgentId) {
    if leave_flow(hub, agent) {
        modes::leave_plan_mode_of(hub, agent).await;
    }
}

/// End `agent`'s flow; returns whether its stage had put it in plan
/// mode ([`give_up_flow`] leaves that too).
pub(crate) fn leave_flow(hub: &AgentHub, agent: AgentId) -> bool {
    let planning = matches!(
        hub.factory_flows.stage(agent),
        Some(
            super::flow::Stage::Assigned
                | super::flow::Stage::Planning
                | super::flow::Stage::Reviewing
        )
    );
    hub.factory_flows.leave(agent);
    planning
}

/// The build of the plan `session` wrote could not start: the flow ends,
/// and what the planning turn was asked is answered now.
pub(crate) fn build_gave_up(state: &LoopState<'_>, session: &AgentSession) {
    let agent = session.agent_id();
    if state.hub.factory_flows.stage(agent) == Some(super::flow::Stage::Building) {
        info!(%agent, "Software factory: the plan could not be built; answering");
        state.hub.factory_flows.leave(agent);
        inbox::answer_seen(&state.hub, agent, &session.messages);
    }
}

/// How a turn ended, for the flow.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TurnState {
    /// It ended well (not failed or stopped)
    pub ok: bool,
    /// The user stopped it to carry on: the flow stays where it was, and
    /// the user's next turn continues it, as that turn answers the report
    /// still owed.
    pub interrupted: bool,
}

/// After a local turn of `agent` that ended as `how`: start what the
/// flow does next. Returns whether the turn's answer waits for it.
pub(crate) async fn after_local_turn(
    state: &mut LoopState<'_>,
    agent: AgentId,
    how: TurnState,
) -> bool {
    let TurnState { ok, interrupted } = how;
    if interrupted && !ok {
        return false;
    }
    let Some(session) = state.idle.get(&agent) else {
        return false;
    };
    let prompt = state.hub.factory_flows.prompt_of(agent);
    let wrote = turn::wrote_plan(&session.messages, prompt.as_deref());
    let written =
        super::review::for_review(&state.hub, agent, &session.messages, prompt.as_deref());
    let asked = turn::asked(&session.messages, prompt.as_deref());
    let shipped = turn::shipping(&session.messages, prompt.as_deref()).finished();
    let kernel = Arc::clone(&session.kernel);
    let folder = kernel.agent_workspace();
    let before = state.hub.factory_flows.stage(agent);
    let end = TurnEnd {
        ok,
        wrote_plan: wrote.as_deref(),
        shipped,
        asked,
    };
    let next = state.hub.factory_flows.turn_ended(agent, end);
    let work = match &next {
        Next::Build(path) => Some(build_work(false, path, &[])),
        Next::AskToShip if shares_folder(&state.hub, agent, &folder) => {
            not_shipped_here(state, agent).await;
            None
        }
        // A local agent runs this aura, which has `git_ship`.
        Next::AskToShip => Some(ship_work(true)),
        Next::LeftPlanning => {
            leave_local_plan_mode(state, agent, &kernel).await;
            None
        }
        Next::AwaitReview(path) => {
            super::review::plan_ready(state, agent, path, written).await;
            None
        }
        Next::Normal => None,
    };
    if let Some(work) = work {
        info!(%agent, ?next, "Software factory: the agent carries on");
        state.queued.push_front(agent, work);
    }
    plan_row::stage_moved(state, agent, before, false).await;
    next.defers_answer()
}

/// After a cloud turn of `agent` that ended `ok` or not with `messages`,
/// its conversation: queue the pushes it made (again: the stream may have
/// lost one), then start what the flow does next, saying so in its chat.
/// Returns whether the turn's answer waits for it.
pub(crate) async fn after_cloud_turn(
    state: &mut LoopState<'_>,
    agent: AgentId,
    how: TurnState,
    messages: &[Message],
) -> bool {
    let TurnState { ok, interrupted } = how;
    let prompt = state.hub.factory_flows.prompt_of(agent);
    let shipped = note_pushes(&state.hub, agent, messages, prompt.as_deref());
    if interrupted && !ok {
        return false;
    }
    let wrote = turn::wrote_plan(messages, prompt.as_deref());
    let written = super::review::for_review(&state.hub, agent, messages, prompt.as_deref());
    let asked = turn::asked(messages, prompt.as_deref());
    let before = follow_turns_list(&state.hub, agent, messages, prompt.as_deref());
    let end = TurnEnd {
        ok,
        wrote_plan: wrote.as_deref(),
        shipped,
        asked,
    };
    let next = state.hub.factory_flows.turn_ended(agent, end);
    let work = match &next {
        Next::Build(path) => {
            leave_plan_mode(state, agent).await;
            AgentUi::new(state.commands.clone(), agent)
                .send(system_message(BUILDING_PLAN.to_string()))
                .await;
            let todos = start_progress(&state.hub, agent, path, messages, prompt.as_deref());
            Some(build_work(true, path, &todos))
        }
        Next::AskToShip => {
            let offers = crate::event_loop::cloud::node_offers_ship(state, agent);
            Some(ship_work(offers))
        }
        Next::LeftPlanning => {
            leave_plan_mode(state, agent).await;
            None
        }
        Next::AwaitReview(path) => {
            super::review::plan_ready(state, agent, path, written).await;
            None
        }
        Next::Normal => None,
    };
    if let Some(work) = work {
        info!(%agent, ?next, "Software factory: the cloud agent carries on");
        state.queued.push_front(agent, work);
    }
    plan_row::stage_moved(state, agent, before, true).await;
    next.defers_answer()
}

/// Put local `agent`, whose `kernel` it is, back in the mode it had before
/// plan mode, when it is in plan mode.
async fn leave_local_plan_mode(
    state: &mut LoopState<'_>,
    agent: AgentId,
    kernel: &aura_agent_kernel::Kernel,
) {
    if state.hub.mode_of(agent) == PermissionMode::Plan {
        let back = state.hub.exit_plan_mode(agent);
        modes::switch_mode(state, agent, kernel, back).await;
    }
}

/// The build of local `agent` is not shipped on its own: other members
/// work in its folder, so a ship would commit their work too. Its flow
/// ends, and its chat says so.
async fn not_shipped_here(state: &LoopState<'_>, agent: AgentId) {
    state.hub.factory_flows.leave(agent);
    let line = "Built. Not shipped on its own: other members work in this folder, \
                so a ship would commit their work too. Call git_ship when it is yours alone.";
    AgentUi::new(state.commands.clone(), agent)
        .send(system_message(line.to_string()))
        .await;
}

/// Queue the pushes cloud `agent`'s turn (`messages`, started with
/// `prompt`) made; returns whether shipping finished (including a clean no-op).
fn note_pushes(hub: &AgentHub, agent: AgentId, messages: &[Message], prompt: Option<&str>) -> bool {
    let shipping = turn::shipping(messages, prompt);
    let shipped = shipping.finished();
    for push in shipping.pushes {
        // Noted now, before the turn's report goes out: the queue hears of
        // the push later.
        crate::event_loop::inbox::note_push_now(hub, agent, &push.branch);
        observe::report(ObservedPush { agent, push });
    }
    shipped
}

/// Where cloud member `agent` was in the flow as its turn (`messages`,
/// started with `prompt`) ended; a turn that built its plan moves the
/// plan's steps on to the todo list it left.
fn follow_turns_list(
    hub: &AgentHub,
    agent: AgentId,
    messages: &[Message],
    prompt: Option<&str>,
) -> Option<super::Stage> {
    let before = hub.factory_flows.stage(agent);
    if let Some(list) = turn::todo_list(messages, prompt) {
        plan_row::follow_turn(&hub.factory_flows, agent, before, &list);
    }
    before
}

/// Keep the plan at `path` that cloud member `agent`'s planning turn
/// (`messages`, started with `prompt`) wrote, for its plan row. Returns
/// its todos, id and content, for the build prompt; none when the call
/// can't be read, and the build then takes them from the plan file.
fn start_progress(
    hub: &AgentHub,
    agent: AgentId,
    path: &str,
    messages: &[Message],
    prompt: Option<&str>,
) -> Vec<(String, String)> {
    let Some((_, plan)) = turn::written_plan(messages, prompt).filter(|(at, _)| at == path) else {
        return Vec::new();
    };
    let todos = plan
        .meta
        .todos
        .iter()
        .map(|todo| (todo.id.clone(), todo.content.clone()))
        .collect();
    hub.factory_flows.progress.start(agent, path, plan);
    todos
}

/// The turn building the plan at `path`: the `/build` work for a local
/// agent, the build prompt for a `cloud` one, whose machine has the plan
/// and whose todo list it seeds with the plan's `todos` (id, content).
pub(in crate::event_loop) fn build_work(
    cloud: bool,
    path: &str,
    todos: &[(String, String)],
) -> Work {
    if cloud {
        Work::Prompt {
            prompt: Prompt::build(build_plan_prompt_on_machine(path, todos)),
            shown: false,
        }
    } else {
        Work::Build {
            path: Some(path.to_string()),
        }
    }
}

/// The turn asking an agent to ship what it built, with `git_ship` when
/// its node `offers_ship`, else with `git_commit_push`.
pub(in crate::event_loop) fn ship_work(offers_ship: bool) -> Work {
    Work::Prompt {
        prompt: Prompt::inbox(ship_prompt(offers_ship).to_string(), Request::Resume),
        shown: false,
    }
}

/// Put cloud agent `agent` back in the mode it had before plan mode,
/// shown in its chat and on its rows ([`modes::leave_plan_mode_of`]).
async fn leave_plan_mode(state: &LoopState<'_>, agent: AgentId) {
    modes::leave_plan_mode_of(&state.hub, agent).await;
}

/// Whether another member of a channel, not its coordinator nor one
/// archived, works in `folder` too.
fn shares_folder(hub: &AgentHub, agent: AgentId, folder: &Path) -> bool {
    let members: Vec<AgentId> = lock(&hub.channel_members).iter().copied().collect();
    let registry = lock(&hub.registry);
    members
        .into_iter()
        .filter(|other| *other != agent)
        .any(|other| {
            let works = registry.find(other).is_some_and(|found| {
                !found.archived
                    && !crate::event_loop::channels::runs_members(found.definition.as_deref())
            });
            works && registry.project_folder(other).as_deref() == Some(folder)
        })
}
