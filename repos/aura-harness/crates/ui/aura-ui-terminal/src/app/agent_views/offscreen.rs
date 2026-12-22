//! Commands for an agent's chat while another agent is on screen: they
//! are applied to its kept view, and what the user should notice about
//! them is raised as an alert or notification.

use super::{is_busy, AgentView};
use crate::app::hud::{Hud, SessionStats};
use crate::app::notifications::Notifications;
use crate::app::{App, NotificationType, SidePanelTab};
use crate::components::Activity;
use crate::events::{QueuedItemView, TodoView, TraceNode, UiCommand};
use crate::renderer::format_elapsed;
use crate::PermissionMode;
use std::time::Instant;

impl App {
    /// Note something about `agent_id` that the user should notice even
    /// when looking elsewhere: it needs an approval, or a long turn ended.
    fn queue_alert(&mut self, agent_id: &str, command: &UiCommand) {
        let on_screen = agent_id == self.active_agent_id || self.active_agent_id.is_empty();
        let message = match command {
            UiCommand::RequestApproval { tool, .. } => {
                format!("{} needs approval to run {tool}", self.agent_name(agent_id))
            }
            UiCommand::Complete => {
                let since = if on_screen {
                    self.ticks.processing_since
                } else {
                    self.switching
                        .views
                        .get(agent_id)
                        .and_then(|v| v.processing_since)
                };
                let Some(elapsed) = since.map(|since| since.elapsed()) else {
                    return;
                };
                if elapsed < self.ticks.alert_settings.notify_after {
                    return;
                }
                format!(
                    "{} finished after {}",
                    self.agent_name(agent_id),
                    format_elapsed(elapsed)
                )
            }
            _ => return,
        };
        self.ticks.alerts.push(message);
    }

    /// Apply `command` to the chat of `agent_id`, on screen or not. One
    /// for a chat off screen asks for a frame ([`Self::take_redraw`]) only
    /// when it changes something on screen.
    pub(in crate::app) fn process_agent_command(&mut self, agent_id: &str, command: UiCommand) {
        self.now.heard(agent_id, &command);
        self.observe_runpod(agent_id, &command);
        self.queue_alert(agent_id, &command);
        if let UiCommand::SetMode(mode) = &command {
            // The Agents panel marks every agent in plan mode, on screen
            // or not; the chat's mode line follows below as before.
            self.set_agent_plan_mode(agent_id, *mode == PermissionMode::Plan);
        }
        if let UiCommand::GraphUpsert { run_id, nodes } = command {
            self.agent_graph_upsert(agent_id, &run_id, nodes);
            return;
        }
        if agent_id == self.active_agent_id || self.active_agent_id.is_empty() {
            self.process_command(command);
            return;
        }
        if let UiCommand::SetQueue(queue) = command {
            self.store_offscreen_queue(agent_id, queue);
            return;
        }
        let asks = matches!(command, UiCommand::RequestApproval { .. });
        if shows_active_agent_only(&command) {
            // The Record and Sandbox panels, the plan strip and the Plans
            // and Tasks tabs show the active agent only.
            return;
        }
        if matches!(
            command,
            UiCommand::AppendText(_) | UiCommand::AppendThinking(_)
        ) && self
            .switching
            .views
            .get_mut(agent_id)
            .is_some_and(|view| view.extend_stream(&command))
        {
            return;
        }
        self.process_offscreen_command(agent_id, command, asks);
    }

    /// A graph update of any agent: into the trace feed and the graph.
    fn agent_graph_upsert(&mut self, agent_id: &str, run_id: &str, nodes: Vec<TraceNode>) {
        self.trace_feed.push(agent_id, run_id, &nodes);
        let graphed = self.upsert_graph(run_id, nodes);
        // Any agent's step may be in the log on screen, as a subagent's.
        self.log.mark_stale();
        let feed_shown = self.sandbox_panel_visible() && self.side.tab == SidePanelTab::Trace;
        self.ticks.redraw |= graphed || feed_shown;
    }

    /// The queue of an agent off screen.
    fn store_offscreen_queue(&mut self, agent_id: &str, queue: Vec<QueuedItemView>) {
        // The queue panel's state is the agent on screen's; this one
        // only stores the queue, and confirms its edits.
        self.confirm_queued_renames(agent_id, &queue);
        self.switching
            .views
            .entry(agent_id.to_string())
            .or_default()
            .hud
            .queue = queue;
        // A confirmed rename shows in the chat's queued previews.
        self.ticks.redraw = true;
    }

    /// Run `command` on the chat of `agent_id`, off screen, swapped in for
    /// the time being, then tell what came of it.
    fn process_offscreen_command(&mut self, agent_id: &str, command: UiCommand, asks: bool) {
        // The view's key goes back with it: no new `String` per command.
        let (key, mut view) = self
            .switching
            .views
            .remove_entry(agent_id)
            .unwrap_or_else(|| (agent_id.to_string(), AgentView::default()));
        let state = self.chat_state;
        let parked = std::mem::take(&mut self.notifications);
        let redraw = self.ticks.redraw;
        // The card open over this agent shows its HUD: what it was.
        let carded = self.card_shows(agent_id).then(|| CardFacts::of(&view.hud));
        let was_busy = view.busy;
        self.swap_chat(&mut view);
        self.chat_state = self.chat_state_for(was_busy);

        self.process_command(command);

        let busy = is_busy(self.chat_state);
        if busy {
            self.ticks.processing_since.get_or_insert_with(Instant::now);
        } else {
            self.ticks.processing_since = None;
        }
        let produced = std::mem::take(&mut self.notifications);
        self.chat_state = state;
        self.swap_chat(&mut view);
        view.busy = busy;
        let card_changed = carded.is_some_and(|before| before != CardFacts::of(&view.hud));
        self.switching.views.insert(key, view);
        if !busy {
            self.shed_views(Some(agent_id));
        }
        self.ticks.redraw = redraw || card_changed;
        self.notifications = parked;
        self.notice_offscreen(agent_id, &produced, asks, (was_busy, busy));
    }

    /// Show what came of a command for the chat of `agent_id` off
    /// screen: the notice it `produced`, that it `asks` for approval, or
    /// that it finished, as it went from busy to not.
    fn notice_offscreen(
        &mut self,
        agent_id: &str,
        produced: &Notifications,
        asks: bool,
        (was_busy, busy): (bool, bool),
    ) {
        // The agent's name only for a notice: most commands raise none.
        let name = || self.agent_name(agent_id);
        let noticed = match produced.current().cloned() {
            Some((message, kind)) => Some((format!("{}: {message}", name()), kind)),
            None if asks => Some((
                format!("{} needs your approval; switch to it to answer", name()),
                NotificationType::Warning,
            )),
            None if was_busy && !busy => {
                Some((format!("{} finished", name()), NotificationType::Success))
            }
            None => None,
        };
        if let Some((text, kind)) = noticed {
            self.notifications.show(Some((text, kind)));
            self.ticks.redraw = true;
        }
    }

    /// Whether the member card open over the frame is `agent_id`'s.
    fn card_shows(&self, agent_id: &str) -> bool {
        self.hovered_channel_member_card()
            .is_some_and(|spot| spot.member.id == agent_id)
    }

    /// Display name of the agent with hex id `agent_id`.
    fn agent_name(&self, agent_id: &str) -> String {
        self.agents
            .iter()
            .find(|a| a.id == agent_id)
            .map_or_else(|| "Agent".to_string(), |a| a.name.clone())
    }

    /// Note in the Agents panel and in the channels' MEMBERS whether the
    /// agent with hex id `agent_id` is in plan mode, until the next list
    /// says otherwise.
    fn set_agent_plan_mode(&mut self, agent_id: &str, on: bool) {
        if let Some(agent) = self.agents.iter_mut().find(|a| a.id == agent_id) {
            if agent.plan_mode != on {
                agent.plan_mode = on;
                self.ticks.redraw = true;
            }
        }
        if self.set_member_plan_mode(agent_id, on) {
            self.ticks.redraw = true;
        }
    }
}

/// Whether `command` is for panels that show the active agent only.
fn shows_active_agent_only(command: &UiCommand) -> bool {
    matches!(
        command,
        UiCommand::NewRecord(_)
            | UiCommand::ClearRecords
            | UiCommand::SetRecords(_)
            | UiCommand::SetSandboxRoot(_)
            | UiCommand::SetShellDir(_)
            | UiCommand::SetSandboxRemote(_)
            | UiCommand::SandboxListing { .. }
            | UiCommand::SandboxFile { .. }
            | UiCommand::SetPlan(_)
            | UiCommand::SetPlans(_)
            | UiCommand::SetTasks(_)
            | UiCommand::UpsertTask(_)
            | UiCommand::UpsertPlan(_)
    )
}

/// What a member's card shows of its HUD: usage, todos and queue. A
/// command that leaves them as they were draws no frame for the card.
#[derive(PartialEq)]
struct CardFacts {
    stats: SessionStats,
    todos: Vec<TodoView>,
    queued: usize,
}

impl CardFacts {
    fn of(hud: &Hud) -> Self {
        Self {
            stats: hud.stats.clone(),
            todos: hud.todos.clone(),
            queued: hud.queue.len(),
        }
    }
}

impl AgentView {
    /// A continuation cannot change the HUD, raise a notice or end a turn.
    /// Keep the view in place instead of removing and swapping it twice per
    /// token. Leave starts, waits, timer setup and idle view shedding to the
    /// regular path, including a stream restarted after a history reload.
    fn extend_stream(&mut self, command: &UiCommand) -> bool {
        if !self.busy || self.processing_since.is_none() || App::is_wait_status(&self.status) {
            return false;
        }
        let Some(last) = self.messages.back_mut() else {
            return false;
        };
        match command {
            UiCommand::AppendText(text) if last.is_streaming() => {
                App::append_reply(last, &mut self.streaming_content, text);
            }
            UiCommand::AppendThinking(text) if matches!(last.activity_step(), Some(Activity::Thinking(step)) if step.running) =>
            {
                App::append_thought(last, text);
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_back_shows_every_delta_and_clears_the_parked_wait() {
        let mut app = App::new();
        app.process_command(UiCommand::SetActiveAgent("front".into()));
        let send = |app: &mut App, command| {
            app.process_command(UiCommand::ForAgent {
                agent_id: "back".into(),
                command: Box::new(command),
            });
        };
        for command in [
            UiCommand::TurnStarted { prompt: None },
            UiCommand::StartThinking,
            UiCommand::AppendThinking("one".into()),
            UiCommand::AppendThinking(" two".into()),
            UiCommand::FinishThinking,
            UiCommand::StartStreaming,
            UiCommand::AppendText("hé".into()),
            UiCommand::SetStatus("Waiting for provider".into()),
            UiCommand::AppendText("llo".into()),
            UiCommand::AppendText("!".into()),
        ] {
            send(&mut app, command);
        }
        assert!(app.messages().is_empty());
        app.process_command(UiCommand::SetActiveAgent("back".into()));
        assert_eq!(app.status(), "Working");
        let Some(Activity::Thinking(step)) = app.messages()[0].activity_step() else {
            panic!("missing thought");
        };
        assert_eq!(step.text, "one two");
        assert_eq!(app.messages()[1].content(), "héllo!");
        app.process_command(UiCommand::FinishStreaming);
        assert_eq!(app.messages()[1].content(), "héllo!");
    }
}
