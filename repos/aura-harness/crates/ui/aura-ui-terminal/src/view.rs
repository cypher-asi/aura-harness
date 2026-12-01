//! What a side panel's list shows, for a front end that draws the panels
//! itself.
//!
//! A list tab builds a [`ListView`] of the items on screen as it renders:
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
use crate::components::{cell_style, content_text, list_row_with_detail, CellState, StatusIcon};
use crate::renderer::empty_line;
use crate::{ContentRun, PaneTab, Theme};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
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

/// A list's items on screen, from `first` on, a row each.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ListView {
    pub items: Vec<ListItem>,
    /// The index of the first item on screen
    pub first: usize,
    /// Items in the whole list
    pub total: usize,
    /// A muted line a blank row under the items, saying what the list
    /// waits for
    pub note: Option<String>,
}

/// One item of a list: its icon, its name and what is said about it.
#[derive(Debug, Clone, PartialEq)]
pub struct ListItem {
    pub state: CellState,
    /// Levels it is indented, under the item that started it
    pub depth: usize,
    pub icon: StatusIcon,
    /// What the item is: the list's first tier
    pub name: String,
    /// What is said about it, muted after its name
    pub detail: Option<String>,
    /// At the row's right end: a time, a step number
    pub end: Option<String>,
}

impl ListItem {
    /// The item as a row `width` columns wide.
    #[must_use]
    pub fn line(&self, width: usize, theme: &Theme) -> Line<'static> {
        let cell = cell_style(theme, self.state, content_text(theme));
        list_row_with_detail(
            width,
            self.depth,
            self.icon.clone(),
            (&self.name, self.detail.as_deref()),
            cell,
            self.end.as_deref(),
        )
    }
}

impl ListView {
    /// The list's rows `width` columns wide: an item a row, then the
    /// note.
    #[must_use]
    pub fn lines(&self, width: u16, theme: &Theme) -> Vec<Line<'static>> {
        let mut lines: Vec<Line<'static>> = self
            .items
            .iter()
            .map(|item| item.line(usize::from(width), theme))
            .collect();
        if let Some(note) = &self.note {
            lines.push(Line::from(""));
            lines.push(empty_line(note, width, theme));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, state: CellState) -> ListItem {
        ListItem {
            state,
            depth: 1,
            icon: StatusIcon::new("✓", Theme::cyber().colors.success),
            name: name.into(),
            detail: Some("ran the suite".into()),
            end: Some("#12".into()),
        }
    }

    fn text(line: &Line<'_>) -> String {
        line.spans.iter().map(|span| &*span.content).collect()
    }

    #[test]
    fn an_item_is_a_list_row_and_the_note_follows_a_blank_row() {
        let theme = Theme::cyber();
        let list = ListView {
            items: vec![
                item("Read the file", CellState::Normal),
                item("Fix the parser", CellState::Selected),
            ],
            first: 0,
            total: 2,
            note: Some("No agents joined yet.".into()),
        };
        let lines = list.lines(40, &theme);
        assert_eq!(lines.len(), 4);
        assert!(text(&lines[0]).starts_with("   ✓  Read the file  ran the suite"));
        assert!(text(&lines[0]).ends_with(" #12 "), "{:?}", text(&lines[0]));
        assert_eq!(text(&lines[2]), "");
        assert_eq!(text(&lines[3]), "  No agents joined yet.");
        let fill = |line: &Line<'_>| line.spans[0].style.bg;
        assert_eq!(fill(&lines[0]), None);
        assert_eq!(fill(&lines[1]), Some(theme.colors.selection));
    }

    #[test]
    fn a_drawn_view_keeps_the_grid_columns_and_takes_out_its_names() {
        let theme = Theme::cyber();
        let view = PaneView {
            tab: PaneTab::Side(crate::SidePanelTab::Trace),
            panel: Rect::new(4, 2, 32, 8),
            rows: Rect::new(5, 3, 30, 3),
            list: ListView {
                items: vec![item("Read the file", CellState::Normal)],
                first: 0,
                total: 1,
                note: None,
            },
        };
        let (buffer, runs) = view.draw(40, &theme);
        assert_eq!(buffer.area, Rect::new(0, 0, 40, 3));
        let row: String = (0..40).map(|x| buffer[(x, 0)].symbol()).collect();
        assert!(row.starts_with("        ✓  Read the file  ran"), "{row:?}");
        assert!(row.ends_with(" #12      "), "{row:?}");
        let name = runs.first().expect("the name is in the content face");
        assert_eq!((name.y, name.x), (0, 11));
        assert!((0..40).all(|x| buffer[(x, 0)].underline_color != crate::components::CONTENT_MARK));
    }
}
