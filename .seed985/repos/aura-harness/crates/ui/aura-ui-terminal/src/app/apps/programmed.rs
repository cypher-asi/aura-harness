//! The programmed agents' instances in the terminal UI: kept as the
//! session sends them, listed in AGENTS under their definitions, opened
//! from there and from MEMBERS, and stopped from their menu
//! (`docs/programmed-agents.md`).
//!
//! A programmed definition has no Start, Edit or Delete: its behavior is
//! code and only the app starts its instances. A click on one opens its
//! first instance. A merge runner serving a channel opens that channel's
//! runner panel, which shows its runs' output; any other instance opens
//! its own panel over the chat (`DetailView::Instance`).

use crate::app::context_menu::{MenuItem, MenuTarget, RowMenu};
use crate::app::{App, DetailView, NotificationType};
use crate::events::{
    InstancePlace, MergeStateView, ProgrammedAction, ProgrammedAgent, ProgrammedInstance, UiEvent,
};
use crate::host::PlacementView;
use crossterm::event::{KeyCode, KeyEvent};

/// A row of AGENTS: a permanent agent, by its index among them (one past
/// the last is the search row's "+"), or a programmed agent's instance,
/// by its index among the instances.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RosterRow {
    Definition(usize),
    Instance(usize),
}

impl App {
    /// The programmed agents' running instances, as the session sent them.
    #[must_use]
    pub fn programmed_instances(&self) -> &[ProgrammedInstance] {
        &self.programmed
    }

    /// The instance with `code`.
    #[must_use]
    pub(crate) fn programmed_instance(&self, code: &str) -> Option<&ProgrammedInstance> {
        self.programmed
            .iter()
            .find(|instance| instance.code == code)
    }

    /// The instance of `agent` that serves channel `channel_id`: the merge
    /// runner of its repo, or the supervisor, which serves every channel.
    #[must_use]
    pub(crate) fn programmed_instance_in(
        &self,
        agent: ProgrammedAgent,
        channel_id: &str,
    ) -> Option<&ProgrammedInstance> {
        self.programmed.iter().find(|instance| {
            instance.agent == agent
                && (instance.channels.is_empty() && agent == ProgrammedAgent::Supervisor
                    || instance.channels.iter().any(|id| id == channel_id))
        })
    }

    /// The programmed agent the permanent agent `name` is, if it is one.
    #[must_use]
    pub(crate) fn programmed_definition(&self, name: &str) -> Option<ProgrammedAgent> {
        self.definitions
            .items
            .iter()
            .find(|definition| definition.name == name)
            .and_then(|definition| definition.programmed)
    }

    /// The rows AGENTS lists, in order: each permanent agent its search
    /// shows, a programmed one followed by its instances.
    #[must_use]
    pub(crate) fn shown_roster_rows(&self) -> Vec<RosterRow> {
        let mut rows = Vec::new();
        for index in self.shown_definitions() {
            rows.push(RosterRow::Definition(index));
            let Some(agent) = self.definitions.items.get(index).and_then(|d| d.programmed) else {
                continue;
            };
            let instances = self.programmed.iter().enumerate();
            let instances = instances.filter(|(_, instance)| instance.agent == agent);
            rows.extend(instances.map(|(at, _)| RosterRow::Instance(at)));
        }
        rows
    }

    /// Open the first instance of the programmed agent `agent`; with none,
    /// AGENTS says so in the chat.
    pub(in crate::app) fn open_programmed(&mut self, agent: ProgrammedAgent) {
        let first = self.programmed.iter().position(|i| i.agent == agent);
        match first {
            Some(index) => self.open_instance(index),
            None => {
                if self.instance_panel().is_some() || self.runner_panel().is_some() {
                    self.close_detail();
                }
            }
        }
    }

    /// Open instance `index`: a merge runner serving a channel opens that
    /// channel's runner panel, any other instance its own panel.
    pub(in crate::app) fn open_instance(&mut self, index: usize) {
        let Some(instance) = self.programmed.get(index) else {
            return;
        };
        let channel = instance.channels.first().cloned();
        let code = instance.code.clone();
        match (instance.agent, channel) {
            (ProgrammedAgent::MergeRunner, Some(channel_id)) => {
                self.open_runner_panel_of(channel_id);
            }
            _ => self.open_detail(DetailView::Instance(code)),
        }
    }

    /// Open the panel of the instance with `code`, as a MEMBERS row of it
    /// does.
    pub(in crate::app) fn open_instance_code(&mut self, code: &str) {
        if let Some(index) = self.programmed.iter().position(|i| i.code == code) {
            self.open_instance(index);
        }
    }

    /// The code of the instance whose panel is over the chat, if one is.
    #[must_use]
    pub fn instance_panel(&self) -> Option<&str> {
        match self.detail.view.as_ref() {
            Some(DetailView::Instance(code)) => Some(code),
            _ => None,
        }
    }

    /// The menu of instance `index`: open it, a merge runner serving a
    /// channel's placement (`/runner status|cloud|local`), and stop it
    /// while it may be.
    pub(in crate::app) fn instance_menu(&self, index: usize) -> Option<RowMenu> {
        let instance = self.programmed.get(index)?;
        let runner = (instance.agent == ProgrammedAgent::MergeRunner
            && !instance.channels.is_empty())
        .then_some([
            MenuItem::RunnerStatus,
            MenuItem::RunCloud,
            MenuItem::RunLocal,
        ]);
        let stop = instance.stoppable.then_some(MenuItem::Stop);
        let items = [MenuItem::Open]
            .into_iter()
            .chain(runner.into_iter().flatten())
            .chain(stop)
            .collect();
        Some((MenuTarget::Instance(instance.code.clone()), items))
    }

    /// Run `item` of the menu of the instance with `code`.
    pub(in crate::app) fn run_instance_item(&mut self, item: MenuItem, code: &str) {
        let requested = match item {
            MenuItem::Open => return self.open_instance_code(code),
            MenuItem::Stop => {
                let stop = ProgrammedAction::Stop {
                    code: code.to_string(),
                };
                self.try_send_event(UiEvent::Programmed(stop));
                return;
            }
            MenuItem::RunnerStatus => None,
            MenuItem::RunCloud => Some(true),
            MenuItem::RunLocal => Some(false),
            _ => return,
        };
        if let Some(channel_id) = self.runner_channel(code) {
            self.request_merge_runner(channel_id, requested);
        }
    }

    /// The channel whose merge runner the instance with `code` is: the
    /// open channel when it serves that one, else the first it serves.
    fn runner_channel(&self, code: &str) -> Option<String> {
        let channels = &self.programmed_instance(code)?.channels;
        let open = self.open_channel().map(|channel| &channel.id);
        open.filter(|open| channels.contains(open))
            .or_else(|| channels.first())
            .cloned()
    }

    /// Ask where channel `channel_id`'s merges land, or move them to the
    /// cloud (`Some(true)`) or this computer (`Some(false)`). The answer
    /// comes in the channel's chat. A move to the cloud while a merge
    /// lands on this computer first asks, with `y`, whether to stop that
    /// merge now; otherwise the move waits for it to finish.
    pub(in crate::app) fn request_merge_runner(
        &mut self,
        channel_id: String,
        requested: Option<bool>,
    ) {
        if requested == Some(true) {
            if let Some(running) = self.merge_landing_here(&channel_id) {
                self.notifications.show(Some((
                    format!(
                        "{running} is landing on this computer. Press y to stop it and move \
                         now (it waits again, uncharged, for the cloud runner); any other key \
                         lets it finish first"
                    ),
                    NotificationType::Warning,
                )));
                self.pending.runner_move = Some(channel_id);
                return;
            }
        }
        self.send_runner_request(channel_id, requested, false);
    }

    /// The merge landing on this computer for channel `channel_id`'s repo,
    /// as `q21 (aura/x)`: one running while its runner is here.
    fn merge_landing_here(&self, channel_id: &str) -> Option<String> {
        let runner = self.programmed_instance_in(ProgrammedAgent::MergeRunner, channel_id);
        if runner.is_some_and(|runner| placement_of(runner) == PlacementView::Cloud) {
            return None;
        }
        let queue = self.channel_queue(channel_id)?;
        let running =
            (queue.entries.iter()).find(|entry| entry.state == MergeStateView::Running)?;
        Some(format!("{} ({})", running.id, running.branch))
    }

    /// Resolve a move to the cloud waiting on `key`: `y` stops the merge
    /// landing here, anything else lets it finish first. Returns `false`
    /// when nothing was waiting.
    pub(in crate::app) fn handle_pending_runner_move(&mut self, key: KeyEvent) -> bool {
        let Some(channel_id) = self.pending.runner_move.take() else {
            return false;
        };
        let stop = matches!(key.code, KeyCode::Char('y' | 'Y'));
        self.send_runner_request(channel_id, Some(true), stop);
        true
    }

    fn send_runner_request(
        &mut self,
        channel_id: String,
        requested: Option<bool>,
        stop_running: bool,
    ) {
        let asked = match requested {
            None => "Asking where merges land",
            Some(true) if stop_running => {
                "Stopping the merge landing here and moving merges to the cloud runner"
            }
            Some(true) => "Asking to land merges on the cloud runner",
            Some(false) => "Asking to land merges on this computer",
        };
        let sent = self.try_send_event(UiEvent::SwitchMergeRunner {
            channel_id,
            requested,
            stop_running,
        });
        let note = if sent {
            (
                format!("{asked}; the answer comes in the channel's chat"),
                NotificationType::Success,
            )
        } else {
            (
                "The session is not connected; nothing was asked".to_string(),
                NotificationType::Warning,
            )
        };
        self.notifications.show(Some(note));
    }
}

/// Where `instance` runs, as the placement items mark it.
pub(crate) fn placement_of(instance: &ProgrammedInstance) -> PlacementView {
    match instance.place {
        InstancePlace::Local => PlacementView::Local,
        InstancePlace::Cloud { .. } => PlacementView::Cloud,
    }
}
