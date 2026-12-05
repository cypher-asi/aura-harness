//! The scrollbars of the panels other than the chat: each list or
//! document a panel body draws records the bar it drew on the panel's
//! right border, with the tab it scrolls.
//!
//! The thumb's place is counted in screen rows, as the bar is drawn. A
//! tab scrolls by its own unit: a list row for most lists, a day heading
//! or a merge for QUEUE, a member for a channel's MEMBERS, a task row for
//! TASKS, a line for a document. [`App::unit_at_line`] turns the first
//! row a drag asks for into that unit, and the drag then scrolls the tab
//! the wheel's way ([`App::scroll_panel_units`]): the list is left where
//! the drag puts it and its highlight stays where it was. The drag sets
//! the tab's scroll outright, from its top, so a list the wheel scrolled
//! past its end, which the next frame keeps inside it, lands where the
//! thumb asks too.

use super::{track_cells, ScrollTarget, ScrollbarArea};
use crate::app::{
    days, AgentsTab, App, Pane, PaneTab, RecordsTab, SidePanelTab, BENCH_ROWS, HISTORY_ROWS,
    MEMORY_ROWS, QUEUE_ROWS, RUN_ROWS,
};
use ratatui::buffer::{Buffer, Cell};

/// A side panel's scrollbar as drawn this frame, with the cells of its
/// track then, to tell what was drawn over it after.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PanelBar {
    pub(super) area: ScrollbarArea,
    pub(super) cells: Vec<Cell>,
}

impl App {
    /// Forget the panels' scrollbars, at the start of a frame that draws
    /// them again.
    pub(crate) fn clear_panel_scrollbars(&mut self) {
        self.select.panel_scrollbars.clear();
    }

    /// Record the scrollbar a panel's body drew into `buffer` for its
    /// tab, which `bar`'s target names. The chat keeps its own (see
    /// [`App::set_chat_scrollbar`]).
    pub(crate) fn note_panel_scrollbar(&mut self, bar: ScrollbarArea, buffer: &Buffer) {
        let ScrollTarget::Panel(tab) = bar.target else {
            return;
        };
        if tab.pane() == Pane::Chat {
            return;
        }
        let cells = track_cells(bar.track, buffer);
        let bars = &mut self.select.panel_scrollbars;
        bars.retain(|drawn| drawn.area.target != bar.target);
        bars.push(PanelBar { area: bar, cells });
    }

    /// The scrollbar drawn for `tab` in the last frame, for tests.
    #[cfg(test)]
    #[doc(hidden)]
    pub(crate) fn panel_scrollbar(&self, tab: PaneTab) -> Option<ScrollbarArea> {
        let target = ScrollTarget::Panel(tab);
        let drawn = self.select.panel_scrollbars.iter();
        drawn.map(|bar| bar.area).find(|bar| bar.target == target)
    }

    /// How many times a drag moved a panel's scrollbar, so a front end
    /// draws again after one.
    pub(crate) const fn panel_scrollbar_moves(&self) -> u64 {
        self.select.scrollbar_moves
    }

    /// Scroll `tab` so its row `first` is on top, as its held scrollbar
    /// `bar` asks. At the end of its travel it goes past the end, which
    /// the next frame keeps at the end, as it does for the wheel: the row
    /// on the last line may start above it. Returns false when its panel
    /// shows another tab by now.
    pub(super) fn scroll_panel_to(&mut self, bar: ScrollbarArea, first: usize) -> bool {
        let ScrollTarget::Panel(tab) = bar.target else {
            return false;
        };
        if self.shown_tab(tab.pane()) != Some(tab) {
            return false;
        }
        let unit = if first >= bar.last {
            isize::MAX
        } else {
            isize::try_from(self.unit_at_line(tab, first)).unwrap_or(isize::MAX)
        };
        self.scroll_panel_units(tab.pane(), -isize::MAX);
        self.scroll_panel_units(tab.pane(), unit);
        let target = ScrollTarget::Panel(tab);
        let drawn = self.select.panel_scrollbars.iter_mut();
        if let Some(bar) = drawn
            .map(|bar| &mut bar.area)
            .find(|bar| bar.target == target)
        {
            bar.first = first;
        }
        self.select.scrollbar_moves = self.select.scrollbar_moves.wrapping_add(1);
        true
    }

    /// The tab `pane` shows; `None` for the chat, whose scrollbar is its
    /// own.
    fn shown_tab(&self, pane: Pane) -> Option<PaneTab> {
        match pane {
            Pane::Agents => Some(PaneTab::Agents(self.agents_tab)),
            Pane::Records => Some(PaneTab::Records(self.records.tab)),
            Pane::Side => Some(
                match self.workflow_tab().filter(|_| self.workflow_on_screen()) {
                    Some(tab) => PaneTab::Workflow(tab),
                    None => PaneTab::Side(self.side.tab),
                },
            ),
            Pane::Chat => None,
        }
    }

    /// The unit `tab` scrolls by that is on screen row `line` of its
    /// list, counted from the list's top. Every tab says how it scrolls,
    /// so a new one does not build until it does.
    pub(crate) fn unit_at_line(&self, tab: PaneTab, line: usize) -> usize {
        match tab {
            PaneTab::Agents(tab) => agents_unit(tab, line),
            PaneTab::Records(RecordsTab::Memory) if self.open_memory().is_none() => {
                line / MEMORY_ROWS
            }
            PaneTab::Records(
                RecordsTab::Memory
                | RecordsTab::Kernel
                | RecordsTab::Members
                | RecordsTab::Policies
                | RecordsTab::Inbox,
            ) => line,
            PaneTab::Side(tab) => self.side_unit(tab, line),
            PaneTab::Workflow(_) if self.workflow_lists_runs() => line / RUN_ROWS,
            PaneTab::Workflow(_) => line,
            PaneTab::Chat(_) => line,
        }
    }

    /// [`Self::unit_at_line`] for a side panel's `tab`.
    fn side_unit(&self, tab: SidePanelTab, line: usize) -> usize {
        match tab {
            SidePanelTab::Tasks => {
                let rows = self.task_list.rows().len();
                (self.task_list.row_at_line(0, line)).unwrap_or(rows.saturating_sub(1))
            }
            SidePanelTab::ChannelMembers => self.channel_member_at_line(line),
            SidePanelTab::ChannelHistory => {
                let rows = self.channel_history_rows(&self.channel_history());
                day_row_at_line(&rows, HISTORY_ROWS, line)
            }
            SidePanelTab::ChannelQueue if self.channel_queue_view().is_some() => {
                day_row_at_line(&self.channel_queue_rows(), QUEUE_ROWS, line)
            }
            SidePanelTab::ChannelQueue
            | SidePanelTab::ChannelInfo
            | SidePanelTab::Files
            | SidePanelTab::Repo
            | SidePanelTab::Processes
            | SidePanelTab::Host
            | SidePanelTab::Trace => line,
        }
    }

    /// The place among the open channel's shown MEMBERS rows of the one
    /// on screen row `line` of the list.
    fn channel_member_at_line(&self, line: usize) -> usize {
        let shown = self.shown_channel_members();
        let mut top = 0;
        for (at, &index) in shown.iter().enumerate() {
            top += self.channel_member_span(index);
            if line < top {
                return at;
            }
        }
        shown.len().saturating_sub(1)
    }
}

/// [`App::unit_at_line`] for the agents panel's `tab`.
const fn agents_unit(tab: AgentsTab, line: usize) -> usize {
    match tab {
        AgentsTab::Bench => line / BENCH_ROWS,
        AgentsTab::Channels
        | AgentsTab::Projects
        | AgentsTab::Roster
        | AgentsTab::Archive
        | AgentsTab::Integrations
        | AgentsTab::Workflows => line,
    }
}

/// The row of a day list `rows`, items `item_rows` tall, on screen row
/// `line`: the last row for a line past them.
fn day_row_at_line(rows: &[days::DayRow], item_rows: usize, line: usize) -> usize {
    days::row_at_line(rows, item_rows, (0, line)).unwrap_or(rows.len().saturating_sub(1))
}
