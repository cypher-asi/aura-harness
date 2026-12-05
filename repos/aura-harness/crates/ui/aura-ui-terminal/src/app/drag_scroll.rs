//! A selection dragged past a panel's top or bottom scrolls the panel
//! under it, the same way in every panel whose rows scroll: the chat's
//! body, the Record panel's lists, the side panel's lists, and the lists
//! docked under the chat, the to-do drawer and the queued messages
//! (`dock_scroll`).
//!
//! A selection started in a panel's scrolling rows (its *scroll view*)
//! counts its rows from that view's first row, so it follows the rows as
//! they scroll. While the pointer is held past the view's top or bottom,
//! each tick (every [`SELECTION_SCROLL_EVERY`]) scrolls the view a row per
//! row the pointer is past the edge, up to [`SELECTION_SCROLL_MOST`], the
//! way the wheel does (a docked list an entry a tick), and the
//! selection's free end follows on the next frame. It stops when the
//! pointer comes back inside, the button is released, or the view can't
//! scroll further that way: a panel whose rows fit never scrolls.
//!
//! Text outside a scroll view (a panel's header, a document panel) is
//! still selected, without scrolling.
//!
//! [`SELECTION_SCROLL_EVERY`]: super::SELECTION_SCROLL_EVERY

use super::dock_scroll::{DockList, ViewOwner};
use super::{App, Pane, RecordsTab, Selection, SidePanelTab, SELECTION_SCROLL_MOST};
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};

impl App {
    /// The rows of `owner` that scroll, as drawn last frame, each with the
    /// row of its content shown on its top row.
    fn scroll_views(&self, owner: ViewOwner) -> Vec<(Rect, usize)> {
        let panel = match owner {
            ViewOwner::Panel(panel) => panel,
            ViewOwner::Dock(list) => {
                return self
                    .dock_view(list)
                    .map(|view| (view.rows, view.top()))
                    .into_iter()
                    .collect();
            }
        };
        let areas = &self.areas;
        let views = match panel {
            // The conversation, the terminal, a benchmark, the log or a
            // view over them: whatever the chat's body scrolls through.
            Pane::Chat => vec![(areas.chat_rows, areas.chat_rows_top)],
            Pane::Agents => Vec::new(),
            Pane::Records => match self.records.tab {
                RecordsTab::Kernel => vec![(areas.record_rows, self.records_scroll())],
                RecordsTab::Members => vec![(areas.member_rows, areas.members_scroll)],
                RecordsTab::Inbox => vec![(areas.inbox_rows, areas.inbox_scroll)],
                RecordsTab::Memory => vec![self.memory_view()],
                RecordsTab::Policies => vec![document(areas.records_document)],
            },
            Pane::Side => match self.side.tab {
                SidePanelTab::Files => vec![(areas.sandbox_rows, areas.sandbox_scroll)],
                SidePanelTab::Repo => vec![(areas.repo_rows, areas.repo_scroll)],
                SidePanelTab::Processes => vec![(areas.process_rows, areas.processes_scroll)],
                SidePanelTab::Trace => vec![(areas.trace_rows, areas.trace_scroll)],
                SidePanelTab::Tasks => {
                    vec![(areas.task_rows, self.task_list.line_of(areas.tasks_scroll))]
                }
                SidePanelTab::ChannelMembers => vec![self.channel_members_view()],
                SidePanelTab::ChannelHistory => vec![self.channel_history_view()],
                SidePanelTab::ChannelQueue => vec![self
                    .channel_queue_view()
                    .unwrap_or_else(|| document(areas.side_document))],
                SidePanelTab::Host | SidePanelTab::ChannelInfo => {
                    vec![document(areas.side_document)]
                }
            },
        };
        views
            .into_iter()
            .filter_map(|(area, top)| area.map(|area| (area, top)))
            .collect()
    }

    /// Note where `panel`'s document tab drew its `rows`, `first` line
    /// on top, for a selection dragged past them to scroll it.
    pub(crate) fn set_document_rows(&mut self, panel: Pane, rows: Rect, first: usize) {
        match panel {
            Pane::Records => self.areas.records_document = Some((rows, first)),
            Pane::Side => self.areas.side_document = Some((rows, first)),
            Pane::Chat | Pane::Agents => {}
        }
    }

    /// A selection started in `panel` at `at`. In the rows a panel
    /// scrolls, it follows them as they scroll; anywhere else it is the
    /// panel's text as it stands.
    pub(super) fn new_selection(&mut self, panel: Pane, at: Position) -> Option<Selection> {
        // Ctrl+C copies what was selected last.
        self.input.selection = None;
        self.select.scroll_step = None;
        self.select.scroll_stuck = None;
        self.select.docked = false;
        self.select.held_click = None;
        let view = self.scroll_view_at(panel, at);
        self.select.scroll_view = view.map(|_| ViewOwner::Panel(panel));
        match view {
            Some((rows, top)) => Some(Selection::new(rows, top, at)),
            None => self
                .selectable_area(panel)
                .map(|bounds| Selection::new(bounds, 0, at)),
        }
    }

    /// The scroll view of `panel` holding screen cell `at`.
    pub(super) fn scroll_view_at(&self, panel: Pane, at: Position) -> Option<(Rect, usize)> {
        self.scroll_views(ViewOwner::Panel(panel))
            .into_iter()
            .find(|(area, _)| area.contains(at))
    }

    /// The first content row the scroll view of the selection shows now,
    /// while the selection is in one.
    pub(super) fn selection_view_top(&self) -> Option<usize> {
        let owner = self.select.scroll_view?;
        let bounds = self.select.selection.as_ref()?.bounds();
        self.scroll_views(owner)
            .into_iter()
            .find(|(area, _)| *area == bounds)
            .map(|(_, top)| top)
    }

    /// Whether the wheel over `panel` scrolls a selection along with its
    /// rows rather than dropping it.
    pub(super) fn wheel_keeps_selection(&self, panel: Pane) -> bool {
        self.select.scroll_view == Some(ViewOwner::Panel(panel))
            && self.selection_view_top().is_some()
    }

    /// Fit the selection to the frame just drawn into `buffer`: follow its
    /// view's scroll, move the held end to the pointer, and keep the rows
    /// in view for copying once they scroll away. A selection in a docked
    /// list waits for the list to draw (`App::track_docked_selection`).
    pub(crate) fn track_selection(&mut self, buffer: &Buffer) {
        if !matches!(self.select.scroll_view, Some(ViewOwner::Dock(_))) {
            self.fit_selection(buffer);
        }
    }

    /// [`Self::track_selection`] for the view just drawn. A step that left
    /// the view where it was found its end: it stops scrolling that way.
    pub(super) fn fit_selection(&mut self, buffer: &Buffer) {
        let Some(top) = self.selection_view_top() else {
            return;
        };
        if let Some((up, before)) = self.select.scroll_step.take() {
            if before == top {
                self.select.scroll_stuck = Some(up);
            }
        }
        let Some(selection) = self.select.selection.as_mut() else {
            return;
        };
        selection.scroll_to(top);
        if let Some(at) = self.select.selecting {
            selection.extend_to(at);
        }
        selection.keep(buffer);
    }

    /// Which way the view should scroll for a selection held past its top
    /// (`true`) or bottom, and by how many rows.
    fn selection_scroll(&self) -> Option<(bool, usize)> {
        let at = self.select.selecting?;
        let bounds = self.select.selection.as_ref()?.bounds();
        self.selection_view_top()?;
        let (up, past) = if at.y < bounds.top() {
            (true, bounds.top() - at.y)
        } else if at.y >= bounds.bottom() {
            (false, at.y + 1 - bounds.bottom())
        } else {
            return None;
        };
        if self.select.scroll_stuck == Some(up) {
            return None;
        }
        Some((up, usize::from(past.min(SELECTION_SCROLL_MOST))))
    }

    /// Whether a selection is held past its view's top or bottom, so the
    /// view keeps scrolling under it while time passes.
    #[must_use]
    pub fn selection_scrolling(&self) -> bool {
        self.selection_scroll().is_some()
            || self.input_drag_scrolling()
            || self.field_drag_scrolling()
    }

    /// Scroll the selection's view one step under a selection dragged
    /// past its top or bottom, as the wheel does: no highlight moves. The
    /// selection's held end follows on the next frame.
    pub(crate) fn scroll_selection(&mut self) {
        let (Some((up, rows)), Some(owner), Some(top)) = (
            self.selection_scroll(),
            self.select.scroll_view,
            self.selection_view_top(),
        ) else {
            return;
        };
        self.select.scroll_step = Some((up, top));
        let panel = match owner {
            ViewOwner::Panel(panel) => panel,
            ViewOwner::Dock(list) => return self.scroll_dock(list, up),
        };
        match (panel, up) {
            (Pane::Chat, true) if self.detail.view.is_some() => self.scroll_detail_up(rows),
            (Pane::Chat, false) if self.detail.view.is_some() => {
                self.scroll_detail_down(rows);
            }
            _ => {
                let rows = isize::try_from(rows).unwrap_or(isize::MAX);
                self.wheel_panel_rows(panel, if up { -rows } else { rows });
            }
        }
    }

    /// Scroll `list`'s entries an entry `up` or down under a selection
    /// held past them: an entry is rows enough for one step.
    fn scroll_dock(&mut self, list: DockList, up: bool) {
        match list {
            DockList::TodoDrawer => {
                self.scroll_todo_drawer(!up, 1);
            }
            DockList::Queue => self.scroll_queue(if up { -1 } else { 1 }),
        }
    }

    /// The pointer dragging the selection moved to `at`: back inside its
    /// view, it may scroll the other way again.
    pub(super) fn drag_selection_to(&mut self, at: Position) {
        let inside = self
            .select
            .selection
            .as_ref()
            .is_some_and(|selection| selection.bounds().contains(at));
        if inside {
            self.select.scroll_stuck = None;
        }
    }
}

/// A document's rows and first line, as a scroll view.
fn document(view: Option<(Rect, usize)>) -> (Option<Rect>, usize) {
    (
        view.map(|(rows, _)| rows),
        view.map_or(0, |(_, first)| first),
    )
}
