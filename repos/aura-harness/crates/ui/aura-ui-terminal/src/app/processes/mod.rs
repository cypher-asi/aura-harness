//! The right-hand panel's tabs, and its Processes list: everything agents
//! and the user have running, with the agent that started each one.

use super::{contains, tab_at, App, DetailView, HoverTarget, NotificationType};
use crate::app::context_menu::{MenuItem, MenuTarget, RowMenu};
use crate::app::file_view::FileView;
use crate::app::wheel_views::WheelList;
use crate::events::{ProcessSummary, UiEvent};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::layout::Rect;
pub use side_tab::SidePanelTab;

impl App {
    /// Which view the panel below the Record panel shows.
    #[must_use]
    pub const fn side_tab(&self) -> SidePanelTab {
        self.side.tab
    }

    /// Rows of the Processes tab, in display order.
    #[must_use]
    pub fn processes(&self) -> &[ProcessSummary] {
        &self.side.processes.items
    }

    /// Highlighted row of the Processes tab.
    #[must_use]
    pub const fn selected_process(&self) -> usize {
        self.side.processes.selected
    }

    /// Record where the side panel's header bar was drawn this frame.
    pub fn set_side_tabs_area(&mut self, area: Rect) {
        self.areas.side_tabs = Some(area);
    }

    /// Record where that bar drew HOST's icon this frame, if it did.
    pub fn set_side_icon_tab_area(&mut self, area: Option<Rect>) {
        self.areas.side_icon_tab = area;
    }

    /// Record where that bar drew each of [`SidePanelTab::LEAD_ICONS`]
    /// this frame, in its order; `None` for an icon not drawn.
    pub(crate) fn set_side_lead_icon_areas(
        &mut self,
        areas: [Option<Rect>; SidePanelTab::LEAD_ICONS.len()],
    ) {
        self.areas.side_lead_icon_tabs = areas;
    }

    /// Record where the process rows were drawn this frame and which row
    /// is at the top.
    pub fn set_process_rows_area(&mut self, area: Rect, scroll: usize) {
        self.areas.process_rows = Some(area);
        self.areas.processes_scroll = scroll;
    }

    /// Keep the highlighted process inside a list `visible_rows` tall,
    /// returning the first row to show.
    pub fn sync_processes_scroll(&mut self, visible_rows: usize) -> usize {
        let list = &self.side.processes;
        self.side.processes.scroll = self.panels.wheel.place(
            WheelList::Processes,
            (list.scroll, list.selected),
            (visible_rows, list.len()),
        );
        self.side.processes.scroll
    }

    /// Show `tab` if the bar lists it: a channel's tabs only while a
    /// channel is open, the agent app's only while none is, and TASKS in
    /// both. Asked for one it doesn't list, nothing changes. One shown in
    /// a channel is the tab every channel opens on from then.
    pub(super) fn show_side_tab(&mut self, tab: SidePanelTab) {
        if !SidePanelTab::tabs(self.channel_open()).contains(&tab) {
            return;
        }
        self.side.tab = tab;
        self.pending.kill = None;
        if self.channel_open() {
            self.channels.pick_side_tab(tab);
        }
    }

    /// Replace the list, keeping the highlight on the same process when it
    /// is still listed, and refreshing an open process detail view.
    pub(super) fn set_processes(&mut self, processes: Vec<ProcessSummary>) {
        self.side.all_processes = processes;
        self.reshow_processes();
        self.absorb_members();
        if let Some(DetailView::Process(open)) = self.detail.view.as_mut() {
            if let Some(fresh) = self.side.all_processes.iter().find(|p| p.id == open.id) {
                **open = fresh.clone();
            }
        }
    }

    /// List the processes the side panel's scope lets through, keeping
    /// the highlight on the same process when it is still listed.
    pub(super) fn reshow_processes(&mut self) {
        let selected_id = self.side.processes.selected_item().map(|p| p.id.clone());
        self.side.processes.items = self
            .side
            .all_processes
            .iter()
            .filter(|process| {
                self.side
                    .process_filter
                    .as_ref()
                    .is_none_or(|agents| super::side_scope::process_in_scope(process, agents))
            })
            .cloned()
            .collect();
        self.side.processes.selected = selected_id
            .and_then(|id| self.side.processes.items.iter().position(|p| p.id == id))
            .unwrap_or(self.side.processes.selected)
            .min(self.side.processes.len().saturating_sub(1));
    }

    /// Processes of agents the side panel's scope leaves out.
    #[must_use]
    pub fn hidden_processes(&self) -> usize {
        self.side.all_processes.len() - self.side.processes.len()
    }

    pub(crate) fn selected_process_data(&self) -> Option<&ProcessSummary> {
        self.side.processes.selected_item()
    }

    pub(in crate::app) fn select_process(&mut self, index: usize) {
        self.side.processes.selected = index.min(self.side.processes.len().saturating_sub(1));
    }

    pub(super) fn open_selected_process(&mut self) {
        if let Some(process) = self.selected_process_data().cloned() {
            self.open_detail(DetailView::Process(Box::new(process)));
        }
    }

    /// Show the agent that started the highlighted process in the chat.
    pub(in crate::app) fn jump_to_selected_owner(&mut self) {
        let Some(process) = self.selected_process_data() else {
            return;
        };
        let target = if process.jump_agent_id.is_empty() {
            process.owner_agent_id.clone()
        } else {
            process.jump_agent_id.clone()
        };
        if target.is_empty() {
            return;
        }
        if target == self.active_agent_id {
            self.notifications.show(Some((
                format!("{} is already open", process.owner_name),
                NotificationType::Success,
            )));
            return;
        }
        self.request_agent_switch(target);
    }

    /// Open a background command's output in the file view.
    pub(in crate::app) fn open_selected_log(&mut self) {
        let Some(path) = self
            .selected_process_data()
            .and_then(|p| p.log_path.clone())
        else {
            self.notifications.show(Some((
                "Only background commands have a log".to_string(),
                NotificationType::Warning,
            )));
            return;
        };
        let view = FileView::load(&path, path.parent());
        self.open_detail(DetailView::File(Box::new(view)));
    }

    /// Ask to confirm killing the highlighted process.
    pub(in crate::app) fn request_kill_selected(&mut self) {
        let Some(process) = self.selected_process_data().cloned() else {
            return;
        };
        if !process.status.is_live() {
            self.notifications.show(Some((
                format!("{} already {}", process.label, process.status.label()),
                NotificationType::Warning,
            )));
            return;
        }
        if !process.killable {
            self.notifications.show(Some((
                format!("{} can't be killed from here", process.label),
                NotificationType::Warning,
            )));
            return;
        }
        self.notifications.show(Some((
            format!(
                "Kill {} {}? Press y to confirm",
                process.kind.label(),
                process.label
            ),
            NotificationType::Warning,
        )));
        self.pending.kill = Some(process.id);
    }

    /// Resolve a pending kill with `key`. Returns `false` when nothing was
    /// pending.
    pub(super) fn handle_pending_kill(&mut self, key: KeyEvent) -> bool {
        let Some(id) = self.pending.kill.take() else {
            return false;
        };
        if matches!(key.code, KeyCode::Char('y' | 'Y')) {
            if let Some(tx) = &self.link.event_tx {
                let _ = tx.try_send(UiEvent::KillProcess(id));
            }
        }
        true
    }

    /// The menu of the process at a screen cell, highlighting it: open the
    /// agent that started it, show its log and kill it, each where it
    /// applies.
    pub(in crate::app) fn process_menu_at(&mut self, column: u16, row: u16) -> Option<RowMenu> {
        let index = self.process_row_at(column, row)?;
        self.select_process(index);
        let process = self.selected_process_data()?;
        let has_owner = !(process.owner_agent_id.is_empty() && process.jump_agent_id.is_empty());
        let offered = [
            (MenuItem::OpenAgent, has_owner),
            (MenuItem::ShowLog, process.log_path.is_some()),
            (MenuItem::Kill, process.status.is_live() && process.killable),
        ];
        let items = offered
            .into_iter()
            .filter_map(|(item, offer)| offer.then_some(item));
        Some((MenuTarget::Process(process.id.clone()), items.collect()))
    }

    /// Run `item` of process `id`'s menu.
    pub(in crate::app) fn run_process_item(&mut self, item: MenuItem, id: &str) {
        let listed = self.processes().iter().position(|process| process.id == id);
        let Some(index) = listed else {
            return;
        };
        self.select_process(index);
        match item {
            MenuItem::OpenAgent => self.jump_to_selected_owner(),
            MenuItem::ShowLog => self.open_selected_log(),
            MenuItem::Kill => self.request_kill_selected(),
            _ => {}
        }
    }

    /// Clicking a tab shows it. Clicking a row highlights it and opens it
    /// over the chat panel at once, the same in every tab: a file, a
    /// process's details, a trace step, a plan (at the clicked todo), a
    /// task's agent; a REPO row's diff goes in the chat. Directories have
    /// nothing to open, so a click folds them; plans and tasks fold when
    /// their fold glyph is clicked.
    /// What a press on the side panel does, once the hit is known.
    pub(super) fn act_side(&mut self, column: u16, row: u16) {
        if self.side_scope_at(column, row) {
            self.toggle_side_scope();
            return;
        }
        if contains(self.areas.side_expand, column, row) {
            self.toggle_side_expanded();
            self.clear_selection();
            return;
        }
        if let Some(tab) = self.side_tab_at(column, row) {
            self.show_side_tab(tab);
            return;
        }
        match self.side.tab {
            SidePanelTab::Files => {
                if let Some(index) = self.sandbox_row_at(column, row) {
                    self.sandbox.select(index);
                    self.activate_selected_sandbox_row();
                }
            }
            SidePanelTab::Repo => self.click_repo(column, row),
            SidePanelTab::Processes => {
                if let Some(index) = self.process_row_at(column, row) {
                    self.select_process(index);
                    self.open_selected_process();
                }
            }
            SidePanelTab::Host => self.click_host(column, row),
            SidePanelTab::Trace => {
                if let Some(index) = self.trace_row_at(column, row) {
                    self.trace_feed.select(index);
                    self.open_selected_trace_entry();
                }
            }
            SidePanelTab::Tasks => self.click_task_row(column, row),
            SidePanelTab::ChannelMembers => self.click_channel_member(column, row),
            SidePanelTab::ChannelHistory => self.click_channel_history(column, row),
            SidePanelTab::ChannelQueue => self.click_channel_queue(column, row),
            SidePanelTab::ChannelInfo => self.click_channel_info(column, row),
        }
    }

    /// The tab whose label or icon is at a screen cell.
    fn side_tab_at(&self, column: u16, row: u16) -> Option<SidePanelTab> {
        let channel_open = self.channel_open();
        if contains(self.areas.side_icon_tab, column, row) {
            return SidePanelTab::icon_tab(channel_open);
        }
        let lead = SidePanelTab::lead_icon_tabs(channel_open)
            .iter()
            .zip(self.areas.side_lead_icon_tabs)
            .find(|&(_, area)| contains(area, column, row));
        if let Some((&tab, _)) = lead {
            return Some(tab);
        }
        tab_at(self.areas.side_tabs, column, row, |width| {
            SidePanelTab::layout(width, channel_open)
        })
    }

    pub(super) fn sandbox_row_at(&self, column: u16, row: u16) -> Option<usize> {
        let rows = self
            .areas
            .sandbox_rows
            .filter(|&rows| contains(Some(rows), column, row))?;
        let index = self.areas.sandbox_scroll + usize::from(row - rows.y);
        (index < self.sandbox.rows().len()).then_some(index)
    }

    pub(super) fn trace_row_at(&self, column: u16, row: u16) -> Option<usize> {
        let rows = self
            .areas
            .trace_rows
            .filter(|&rows| contains(Some(rows), column, row))?;
        let index = self.areas.trace_scroll + usize::from(row - rows.y);
        (index < self.trace_feed.len()).then_some(index)
    }

    fn process_row_at(&self, column: u16, row: u16) -> Option<usize> {
        let rows = self
            .areas
            .process_rows
            .filter(|&rows| contains(Some(rows), column, row))?;
        let index = self.areas.processes_scroll + usize::from(row - rows.y);
        (index < self.side.processes.len()).then_some(index)
    }

    /// Clickable item of the side panel at a screen cell: a tab label, or
    /// a row of the open tab.
    pub(super) fn hovered_side_panel(&self, column: u16, row: u16) -> Option<HoverTarget> {
        if self.side_scope_at(column, row) {
            return Some(HoverTarget::SideScope);
        }
        if contains(self.areas.side_expand, column, row) {
            return Some(HoverTarget::ExpandSide);
        }
        if let Some(tab) = self.side_tab_at(column, row) {
            return Some(HoverTarget::SideTab(tab));
        }
        match self.side.tab {
            SidePanelTab::Files => self
                .sandbox_row_at(column, row)
                .map(HoverTarget::SandboxRow),
            SidePanelTab::Repo => self.hovered_repo(column, row),
            SidePanelTab::Processes => self
                .process_row_at(column, row)
                .map(HoverTarget::ProcessRow),
            SidePanelTab::Host => self.hovered_host(column, row),
            SidePanelTab::Trace => self.trace_row_at(column, row).map(HoverTarget::TraceRow),
            SidePanelTab::Tasks => self.task_row_at(column, row).map(HoverTarget::TaskRow),
            SidePanelTab::ChannelMembers => self
                .channel_member_code_at(column, row)
                .map(HoverTarget::ChannelMemberCode)
                .or_else(|| {
                    self.channel_member_name_at(column, row)
                        .map(HoverTarget::ChannelMemberName)
                })
                .or_else(|| {
                    self.channel_member_row_at(column, row)
                        .map(HoverTarget::ChannelMemberRow)
                }),
            SidePanelTab::ChannelHistory => self
                .channel_history_merge_at(column, row)
                .map(HoverTarget::ChannelHistoryMerge)
                .or_else(|| {
                    self.channel_history_row_at(column, row)
                        .map(HoverTarget::ChannelHistoryRow)
                }),
            SidePanelTab::ChannelQueue => self.hovered_channel_queue(column, row),
            SidePanelTab::ChannelInfo => self.hovered_channel_info(column, row),
        }
    }
}

/// Whether `column` falls on the icon of a side-panel row drawn at
/// `depth` in rows starting at `rows_x`: the icon column of
/// `components::list_row`, the row's inset and two per level in.
pub(super) fn on_row_icon(column: u16, rows_x: u16, depth: usize) -> bool {
    let start = crate::components::ROW_INSET + 2 * depth;
    let offset = usize::from(column.saturating_sub(rows_x));
    column >= rows_x && (start..start + crate::animation::AURA_WIDTH + 1).contains(&offset)
}

mod side_tab;
#[cfg(test)]
mod tests;
