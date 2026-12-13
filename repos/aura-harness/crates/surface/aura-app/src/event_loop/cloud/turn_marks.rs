//! What a cloud turn notes as its events come: on its agent's rows, that
//! it waits for the one under way on its machine or that Aura reconnects
//! to it; and, for its chat's boot console, whether the machine wakes.

use super::*;

/// What a cloud turn of `agent` notes for its rows and its peers as it
/// goes: that it waits for the one already under way on its machine (on
/// while it does, off once anything else of the turn comes, and off when
/// the turn ends), and that it implements. Its machine doesn't hold it to
/// plan mode, so a turn asked to plan can start editing, committing or
/// pushing; it is out of plan mode from that call on.
pub(in crate::event_loop) struct WaitingMark {
    pub(in crate::event_loop) hub: Arc<AgentHub>,
    pub(in crate::event_loop) agent: AgentId,
}

impl WaitingMark {
    /// Note it on or off, `waiting`; the rows show it at once.
    pub(super) async fn set(&self, waiting: bool) {
        self.note(waiting, false).await;
    }

    /// Note whether the turn waits and whether it is being reconnected
    /// to; the rows show a change at once.
    async fn note(&self, waiting: bool, reconnecting: bool) {
        let status = &self.hub.status;
        let waits = status.set_waiting(self.agent, waiting);
        let reconnects = status.set_reconnecting(self.agent, reconnecting);
        if waits || reconnects {
            self.hub.send_agent_list().await;
        }
    }

    /// Note what `event` says of the turn: a status of waiting or of
    /// reconnecting holds until anything else of the turn comes.
    pub(super) async fn see(&self, event: &RemoteEvent) {
        self.note(says_waiting(event), says_reconnecting(event))
            .await;
        self.follow_helpers(event).await;
        self.follow_plan_calls(event).await;
        if let RemoteEvent::ToolStart { name, .. } = event {
            // The turn did something: it is a task now.
            super::board::touch(&self.hub, self.agent).await;
            if crate::event_loop::modes::implements(name) {
                // Its task builds now, whether or not a plan was written.
                let built = self.hub.factory_flows.build_unplanned(self.agent);
                let left =
                    crate::event_loop::modes::leave_plan_mode_of(&self.hub, self.agent).await;
                if built || left {
                    info!(agent = %self.agent, tool = %name, "A cloud turn asked to plan implements; it builds, out of plan mode");
                }
            }
        }
    }

    /// Follow the helper tasks the turn hands out while the factory
    /// builds its plan, and show its plan row again when one finishing
    /// moves its step under way ([`plan_row::sub_work_moved`]).
    ///
    /// [`plan_row::sub_work_moved`]: crate::event_loop::factory::plan_row::sub_work_moved
    async fn follow_helpers(&self, event: &RemoteEvent) {
        use crate::event_loop::factory::plan_row;
        let flows = &self.hub.factory_flows;
        if !plan_row::follows_sub_work(flows, self.agent) {
            return;
        }
        let work = &flows.step_work;
        match event {
            RemoteEvent::ToolStart { id, name } => work.call_started(self.agent, id, name),
            RemoteEvent::ToolInput { id, input } => work.call_input(self.agent, id, input),
            RemoteEvent::ToolResult { id, is_error, .. }
                if work.call_ended(self.agent, id, !is_error) =>
            {
                plan_row::sub_work_moved(&self.hub, self.agent).await;
            }
            _ => {}
        }
    }
    /// Follow the `create_plan` calls of the turn while its agent is in the
    /// factory's flow: the plan one saves is the one its plan row tracks
    /// at once, also when the turn goes straight on to build it
    /// ([`plan_row::plan_written`]).
    ///
    /// [`plan_row::plan_written`]: crate::event_loop::factory::plan_row::plan_written
    async fn follow_plan_calls(&self, event: &RemoteEvent) {
        use crate::event_loop::factory::plan_row;
        let flows = &self.hub.factory_flows;
        let calls = &flows.progress.calls;
        match event {
            RemoteEvent::ToolStart { id, name } if flows.stage(self.agent).is_some() => {
                calls.started(self.agent, id, name);
            }
            RemoteEvent::ToolInput { id, input } => calls.input(self.agent, id, input),
            RemoteEvent::ToolResult {
                id,
                result,
                is_error,
            } => {
                if let Some((path, plan)) = calls.ended(self.agent, id, (result, !is_error)) {
                    plan_row::plan_written(&self.hub, self.agent, &path, plan).await;
                }
            }
            _ => {}
        }
    }
}

/// Whether `event` says the app reconnects to its running turn.
fn says_reconnecting(event: &RemoteEvent) -> bool {
    matches!(event, RemoteEvent::Status(status) if status == crate::cloud::hub::RECONNECTING)
}

/// Whether `event` says its turn waits for the one under way on its
/// machine.
fn says_waiting(event: &RemoteEvent) -> bool {
    matches!(event, RemoteEvent::Status(status) if status.starts_with(crate::cloud::hub::WAITING))
}

/// Show the plan-limit fallback `event` tells of, if it is one, in the
/// chat and on the agent's rows. Returns whether it was.
pub(super) async fn shows_plan_fallback(
    ui: &AgentUi,
    extras: &super::forward::TurnExtras,
    event: &RemoteEvent,
) -> bool {
    let RemoteEvent::PlanFallback(notice) = event else {
        return false;
    };
    let rows = extras.waiting.as_ref().map(|mark| (&*mark.hub, mark.agent));
    crate::event_loop::subagents::show_plan_fallback(rows, ui, notice).await;
    true
}

/// Show the todo list `event` carries, if it is one: in the chat's to-do
/// drawer, and, through the agent whose rows the turn marks, on the plan
/// row of the plan the factory builds ([`plan_row::todos_updated`]).
/// Returns whether it was.
///
/// [`plan_row::todos_updated`]: crate::event_loop::factory::plan_row::todos_updated
pub(super) async fn follows_todos(
    ui: &AgentUi,
    extras: &super::forward::TurnExtras,
    event: &RemoteEvent,
) -> bool {
    let RemoteEvent::Todos(items) = event else {
        return false;
    };
    ui.send(UiCommand::SetTodos(crate::event_loop::hud::todo_views(
        items,
    )))
    .await;
    if let Some(mark) = &extras.waiting {
        super::board::set_items(&mark.hub, mark.agent, items).await;
        crate::event_loop::factory::plan_row::todos_updated(&mark.hub, ui, mark.agent, items).await;
    }
    true
}

/// What a turn's boot console is, from its first event: a wake, an
/// update of an awake machine's node, or a reconnect; and the title its
/// agent's rows give its steps.
pub(super) fn console_kind(event: &BootEvent) -> (BootKind, &'static str) {
    use aura_engine_cloud::BootStage;
    let stage = match event {
        BootEvent::Plan(stages) => stages.first().copied(),
        BootEvent::Stage { stage, .. }
        | BootEvent::Log { stage, .. }
        | BootEvent::Progress { stage, .. }
        | BootEvent::Waiting { stage, .. } => Some(*stage),
        BootEvent::Fact { .. } => None,
    };
    if wakes(event) {
        return (BootKind::Wake, "Waking");
    }
    match stage {
        Some(BootStage::CheckVersion) => (BootKind::Update, "Updating"),
        _ => (BootKind::Reconnect, "Reconnecting"),
    }
}

/// Whether `event`, a machine's first boot step, is a wake.
pub(super) fn wakes(event: &BootEvent) -> bool {
    use aura_engine_cloud::BootStage;
    match event {
        BootEvent::Plan(stages) => stages.contains(&BootStage::Wake),
        BootEvent::Stage { stage, .. }
        | BootEvent::Log { stage, .. }
        | BootEvent::Progress { stage, .. } => *stage == BootStage::Wake,
        _ => false,
    }
}
