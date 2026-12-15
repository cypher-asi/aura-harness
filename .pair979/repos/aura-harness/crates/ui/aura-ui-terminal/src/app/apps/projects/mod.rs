//! The PROJECTS app: the listed agents under their projects, each with the
//! agents it spawned below it. Rows fold, open a project's info, start a
//! project or an agent in one, and put an agent on screen.

mod folders;
mod mouse;
mod tree;

use crate::app::{App, ProjectListRow};
use ratatui::layout::Rect;

impl App {
    /// Highlight projects-list row `row`. Landing on an agent switches to it.
    /// Only agents and the search row's "+" take the highlight: project headers
    /// are stepped over in the direction of travel, or the other way at
    /// the end of the list.
    pub(in crate::app) fn select_agent_row(&mut self, row: usize) {
        self.panels
            .wheel
            .release(crate::app::wheel_views::WheelList::Projects);
        let rows = self.project_rows();
        if rows.is_empty() {
            self.project_list.selected = 0;
            return;
        }
        let target = row.min(rows.len() - 1);
        let takes_highlight = |&row: &usize| {
            matches!(
                rows[row],
                ProjectListRow::Agent { .. } | ProjectListRow::NewProject
            )
        };
        let found = if target < self.project_list.selected {
            (0..=target)
                .rev()
                .find(takes_highlight)
                .or_else(|| (target..rows.len()).find(takes_highlight))
        } else {
            (target..rows.len())
                .find(takes_highlight)
                .or_else(|| (0..=target).rev().find(takes_highlight))
        };
        let Some(row) = found else {
            return;
        };
        self.project_list.selected = row;
        if let Some(ProjectListRow::Agent { index }) = rows.get(self.project_list.selected) {
            let agent_id = self.agents[*index].id.clone();
            self.request_agent_switch(agent_id);
        }
    }

    /// Act on the highlighted projects-list row: fold a project, switch to
    /// an agent, or create one from the search row's "+".
    pub(in crate::app) fn activate_agent_row(&mut self) {
        self.panels
            .wheel
            .release(crate::app::wheel_views::WheelList::Projects);
        match self.project_rows().get(self.project_list.selected).copied() {
            Some(ProjectListRow::Project { root, .. }) => self.toggle_project(root),
            Some(ProjectListRow::Agent { index }) => {
                let agent_id = self.agents[index].id.clone();
                self.request_agent_switch(agent_id);
            }
            Some(ProjectListRow::NewProject) | None => self.prompt_new_project(),
            Some(ProjectListRow::EmptyProject { .. }) => {}
        }
    }

    /// Switch to the agent `delta` rows away from the active one.
    pub(in crate::app) fn switch_agent_by(&mut self, delta: isize) {
        if self.agents.is_empty() {
            return;
        }
        let current = self
            .agents
            .iter()
            .position(|a| a.id == self.active_agent_id)
            .unwrap_or(0);
        let last = self.agents.len() - 1;
        let target = current.saturating_add_signed(delta).min(last);
        self.reveal_agent(target);
        let row = self.row_of_agent(target).unwrap_or(0);
        self.select_agent_row(row);
    }

    /// First visible line of the agents list.
    #[must_use]
    pub const fn agents_scroll(&self) -> usize {
        self.project_list.scroll
    }

    /// Keep the highlighted projects-list row inside a list `visible_rows`
    /// tall. The search row's "+" is over the list, so it never scrolls.
    /// After the wheel scrolled the list, it stays put until the highlight
    /// moves again.
    pub fn sync_agents_scroll(&mut self, visible_rows: usize) {
        let total = self.listed_project_rows();
        let visible = visible_rows.max(1);
        let list = &self.project_list;
        self.project_list.scroll = self.panels.wheel.place(
            crate::app::wheel_views::WheelList::Projects,
            (list.scroll, list.selected),
            (visible, total),
        );
    }

    /// Projects-list rows that scroll: all but the search row's "+"
    /// (`NewProject`, the last).
    pub(in crate::app) fn listed_project_rows(&self) -> usize {
        self.project_rows().len().saturating_sub(1)
    }

    /// Record where the agents list rows were drawn this frame.
    pub fn set_agent_rows_area(&mut self, area: Rect) {
        self.areas.agent_rows = Some(area);
    }

    /// Record where the search row's "+", which makes a new project, was
    /// drawn this frame.
    pub fn set_new_project_area(&mut self, area: Rect) {
        self.areas.new_project_row = Some(area);
    }

    /// Scroll the projects list `delta` rows, leaving the highlight where
    /// it is; down stops at the last row.
    pub(in crate::app) fn scroll_project_rows(&mut self, delta: isize) {
        let scroll = self.project_list.scroll.saturating_add_signed(delta);
        self.project_list.scroll = if delta > 0 {
            let visible = self
                .areas
                .agent_rows
                .map_or(1, |area| usize::from(area.height));
            scroll.min(self.listed_project_rows().saturating_sub(visible))
        } else {
            scroll
        };
        self.panels
            .wheel
            .detach(crate::app::wheel_views::WheelList::Projects);
    }

    /// Get the selected agent index.
    #[must_use]
    pub const fn selected_agent(&self) -> usize {
        self.project_list.selected
    }
}
