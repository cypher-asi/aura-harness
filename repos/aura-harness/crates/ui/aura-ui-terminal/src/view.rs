//! What a side panel's list shows, for a front end that draws the panels
//! itself.
//!
//! A list tab builds a [`ListView`] of the rows on screen as it renders:
//! what each item is and how it stands, not cells. The terminal draws the
//! view through the list widgets ([`ListView::lines`]). A front end that
//! hosts the panels ([`App::set_host_panels`](crate::App::set_host_panels))
//! gets the same views ([`App::pane_views`](crate::App::pane_views)) and
//! draws them itself, so the two front ends show one list. Until it sets
//! them out its own way, [`PaneView::draw`] gives it the rows as the
//! terminal draws them.
//!
//! The terminal UI still lays a hosted list out in the grid, so clicks,
//! the wheel and text selection keep working on its cells.

use crate::app::content_runs_in;
use crate::components::{
    cell_style, content_text, list_row_ending, mark_drop, tree_row, truncate_record_info,
    AgentRowEnd, CellState, DropLine, StatusIcon, ROW_INSET,
};
use crate::events::RecordStatus;
use crate::renderer::{empty_line, record_line};
use crate::{ContentRun, PaneTab, Theme};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Widget};

/// One panel's list as it is on screen this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct PaneView {
    /// The tab showing
    pub tab: PaneTab,
    /// The panel's body, its borders included, below its title bar
    pub panel: Rect,
    /// Where the list's rows are: inside the borders, below the blank row
    /// on top, cut to the rows that fit at the list pitch
    pub rows: Rect,
    /// The panel's bottom row, under the rows, when the list pins an item
    /// there ([`ListView::pinned`])
    pub pinned: Option<Rect>,
    pub list: ListView,
}

impl PaneView {
    /// The list's rows as the terminal draws them, in a buffer `width`
    /// columns wide, the grid's, and as tall as the rows: the list's row
    /// `k` is the buffer's row `k`, its columns where the grid has them.
    /// Its words in the content face come out of the cells as runs on
    /// those rows.
    #[must_use]
    pub fn draw(&self, width: u16, theme: &Theme) -> (Buffer, Vec<ContentRun>) {
        let mut buffer = Buffer::empty(Rect::new(0, 0, width, self.rows.height));
        let rows = Rect { y: 0, ..self.rows }.intersection(buffer.area);
        Paragraph::new(self.list.lines(self.rows.width, theme)).render(rows, &mut buffer);
        let runs = content_runs_in(&mut buffer);
        (buffer, runs)
    }
}

/// A list's rows on screen, from `first` on.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ListView {
    pub rows: Vec<ListRow>,
    /// The index of the first row on screen
    pub first: usize,
    /// Rows in the whole list
    pub total: usize,
    /// What the list says on its first row while it has nothing to list
    pub empty: Option<String>,
    /// A muted line a blank row under the rows, saying what the list
    /// waits for
    pub note: Option<String>,
    /// The item on the panel's bottom row, under the list however it
    /// scrolls: what adds to it, such as "New channel"
    pub pinned: Option<ListItem>,
    /// Where a dragged item would land, by the list's row indexes
    pub drop: Option<DropLine>,
}

/// One row of a list.
#[derive(Debug, Clone, PartialEq)]
pub enum ListRow {
    Item(ListItem),
    /// A header over the items under it, as ARCHIVE heads each day
    Heading(String),
    /// A kernel record, in KERNEL's columns
    Record(RecordRow),
}

/// A kernel record as KERNEL lists it: its number, status and kind, what
/// it is about and its group when it has those columns, then the rest of
/// what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordRow {
    /// Selected while the record is shown over the chat
    pub state: CellState,
    pub seq: u64,
    pub status: RecordStatus,
    /// Its transaction's kind, such as `ToolCall`
    pub kind: String,
    /// What it is about and its group, such as a tool and the tool's
    /// group, for a record with those columns
    pub what: Option<(String, String)>,
    /// The rest of what it says, after the columns
    pub detail: String,
}

/// One item of a list: its icon, its name and what is said about it.
#[derive(Debug, Clone, PartialEq)]
pub struct ListItem {
    pub state: CellState,
    /// Levels it is indented, under the item that started it
    pub depth: usize,
    /// In a list drawn as a tree, its lines up to the item: a column for
    /// each level above it, `│` where that level goes on, then the branch
    /// to it, `├` or `└`, which runs on to its name; empty at the top
    /// level. A tree's items have no detail.
    pub guides: Option<String>,
    pub icon: StatusIcon,
    /// What the item is: the list's first tier
    pub name: String,
    /// What is said about it, muted after its name
    pub detail: Option<String>,
    /// At the row's right end
    pub end: Option<RowEnd>,
}

/// What an item's row ends in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowEnd {
    /// A time, a step number
    Text(String),
    /// A code in a column `column` wide, the width of the list's widest,
    /// as the roster's rows end in their abbreviations; left out of a row
    /// too narrow to keep the name readable beside it
    Code { code: Option<String>, column: usize },
}

impl ListItem {
    /// The item `name` with `icon` and nothing more.
    #[must_use]
    pub fn new(state: CellState, icon: StatusIcon, name: impl Into<String>) -> Self {
        Self {
            state,
            depth: 0,
            guides: None,
            icon,
            name: name.into(),
            detail: None,
            end: None,
        }
    }

    /// The item as a row `width` columns wide.
    #[must_use]
    pub fn line(&self, width: usize, theme: &Theme) -> Line<'static> {
        let cell = cell_style(theme, self.state, content_text(theme));
        let end = match &self.end {
            None => AgentRowEnd::time(None),
            Some(RowEnd::Text(text)) => AgentRowEnd::time(Some(text)),
            Some(RowEnd::Code { code, column }) => {
                AgentRowEnd::definition(width, (code.as_deref(), *column))
            }
        };
        let icon = self.icon.clone();
        match &self.guides {
            Some(guides) => tree_row(
                width,
                (guides, theme.colors.faint),
                icon,
                (&self.name, None),
                cell,
                (&end, None),
                &[],
            ),
            None => list_row_ending(
                width,
                self.depth,
                icon,
                (&self.name, self.detail.as_deref()),
                cell,
                &end,
            ),
        }
    }
}

impl ListRow {
    /// The item on the row, unless it is a heading or a record.
    #[must_use]
    pub const fn item(&self) -> Option<&ListItem> {
        match self {
            Self::Item(item) => Some(item),
            Self::Heading(_) | Self::Record(_) => None,
        }
    }

    /// The row `width` columns wide; a heading is in capitals from the
    /// icon column on, in the names' gray.
    #[must_use]
    pub fn line(&self, width: usize, theme: &Theme) -> Line<'static> {
        match self {
            Self::Item(item) => item.line(width, theme),
            Self::Record(record) => record_line(record, width, theme),
            Self::Heading(label) => {
                let room = width.saturating_sub(2 * ROW_INSET);
                let label = truncate_record_info(&label.to_uppercase(), room);
                Line::from(Span::styled(
                    format!("{:ROW_INSET$}{label}", ""),
                    content_text(theme),
                ))
            }
        }
    }
}

impl ListView {
    /// The list's rows `width` columns wide: a row each, the edge a
    /// dragged item would land on underlined in the accent, then the
    /// note. With nothing to list, the line saying so.
    #[must_use]
    pub fn lines(&self, width: u16, theme: &Theme) -> Vec<Line<'static>> {
        if let (true, Some(empty)) = (self.rows.is_empty(), &self.empty) {
            return vec![empty_line(empty, width, theme)];
        }
        let columns = usize::from(width);
        let mut lines: Vec<Line<'static>> = self
            .rows
            .iter()
            .zip(self.first..)
            .map(|(row, index)| {
                let mut line = row.line(columns, theme);
                mark_drop(&mut line, self.drop, index, columns, theme.colors.success);
                line
            })
            .collect();
        if let Some(note) = &self.note {
            lines.push(Line::from(""));
            lines.push(empty_line(note, width, theme));
        }
        lines
    }

    /// The pinned item as a row `width` columns wide.
    #[must_use]
    pub fn pinned_line(&self, width: u16, theme: &Theme) -> Option<Line<'static>> {
        let item = self.pinned.as_ref()?;
        Some(item.line(usize::from(width), theme))
    }
}

#[cfg(test)]
mod tests;
