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
use crate::app::{App, DetailView};
use crate::events::{ProgrammedAction, ProgrammedAgent, ProgrammedInstance, UiEvent};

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

    /// The menu of instance `index`: open it, and stop it while it may be.
    pub(in crate::app) fn instance_menu(&self, index: usize) -> Option<RowMenu> {
        let instance = self.programmed.get(index)?;
        let stop = instance.stoppable.then_some(MenuItem::Stop);
        let items = [MenuItem::Open].into_iter().chain(stop).collect();
        Some((MenuTarget::Instance(instance.code.clone()), items))
    }

    /// Run `item` of the menu of the instance with `code`.
    pub(in crate::app) fn run_instance_item(&mut self, item: MenuItem, code: &str) {
        match item {
            MenuItem::Open => self.open_instance_code(code),
            MenuItem::Stop => {
                let stop = ProgrammedAction::Stop {
                    code: code.to_string(),
                };
                self.try_send_event(UiEvent::Programmed(stop));
            }
            _ => {}
        }
    }
}
