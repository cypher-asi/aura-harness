//! What every panel is drawn in: its bordered body block, the padding
//! inside the border, the [`Body`] that holds the tab's rows and the
//! scrollbar on its right border.
//!
//! A panel's rows start on the first row under its top border and run to
//! the last row above its bottom border. Its headings and text keep
//! [`PAD_SIDE`] blank columns inside each side. A list's rows run from
//! one border to the other, so a selected or hovered row's fill meets
//! them, and keep their own blank at the left
//! ([`ROW_INSET`](crate::components::ROW_INSET)), as do the heads over
//! the columns of a list.

use crate::components::InfoDoc;
use crate::view::{BodyView, DocView, ListView, PaneView};
use crate::{App, PaneTab, Theme};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::Line,
    widgets::{Block, Borders, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState},
    Frame,
};

/// Columns a panel's headings and text keep blank inside each side
/// border.
pub(super) const PAD_SIDE: u16 = 2;

/// `area` inside its blank side columns, where headings and text go. An
/// area too narrow for them keeps its columns.
pub(crate) const fn pad_sides(area: Rect) -> Rect {
    if area.width <= 2 * PAD_SIDE {
        return area;
    }
    Rect {
        x: area.x + PAD_SIDE,
        width: area.width - 2 * PAD_SIDE,
        ..area
    }
}

/// Draw a panel's bordered body in `area`, below its header bar, returning
/// where its rows go, everything inside its border, when it has any. A
/// `hosted` bar is open at the bottom, so the body's top border joins its
/// sides.
pub(super) fn render_body_block(
    frame: &mut Frame,
    area: Rect,
    hosted: bool,
    theme: &Theme,
) -> Option<Rect> {
    let block = body_block(hosted, theme);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    (inner.height > 0).then_some(inner)
}

/// The border of a panel's body, below its header bar. With the panel's
/// borders off its lines are blank, and the body keeps its size; the
/// main panel's keeps its bottom line while sections sit under it
/// (`Theme::body_bottom_rule`), the rule on top of the first of them.
pub(super) fn body_block<'a>(hosted: bool, theme: &Theme) -> Block<'a> {
    let border_color = border_color(theme);
    let border_set = if !theme.panel_borders {
        ratatui::symbols::border::Set {
            horizontal_bottom: if theme.body_bottom_rule { "─" } else { " " },
            ..ratatui::symbols::border::EMPTY
        }
    } else if hosted {
        ratatui::symbols::border::Set {
            top_left: "├",
            top_right: "┤",
            ..ratatui::symbols::border::PLAIN
        }
    } else {
        ratatui::symbols::border::PLAIN
    };
    Block::default()
        .borders(Borders::ALL)
        .border_set(border_set)
        .border_style(Style::default().fg(border_color))
}

/// The border of a part stacked under the Chat body, the line above it
/// being the border of the part above: its sides and bottom. With the
/// panels' borders off only the bottom stays, a rule between the parts,
/// and the part keeps its size.
pub(super) fn stacked_block<'a>(theme: &Theme) -> Block<'a> {
    let border_set = if theme.panel_borders {
        ratatui::symbols::border::PLAIN
    } else {
        ratatui::symbols::border::Set {
            vertical_left: " ",
            vertical_right: " ",
            bottom_left: " ",
            bottom_right: " ",
            ..ratatui::symbols::border::PLAIN
        }
    };
    Block::default()
        .borders(Borders::LEFT | Borders::RIGHT | Borders::BOTTOM)
        .border_set(border_set)
        .border_style(Style::default().fg(border_color(theme)))
}

/// Draw a rule across `inner`, the inside of the panel bordered by
/// `panel`, on its row `y`, in the border's color: the divider between
/// two parts of one panel's body. With the panel's borders on, its ends
/// join the side borders; off, the rule stays and the sides stay blank,
/// as the main panel's inline sections keep theirs.
pub(super) fn render_divider(
    frame: &mut Frame,
    (panel, inner): (Rect, Rect),
    y: u16,
    theme: &Theme,
) {
    let style = Style::default().fg(border_color(theme));
    let buf = frame.buffer_mut();
    for x in inner.left()..inner.right() {
        if let Some(cell) = buf.cell_mut((x, y)) {
            cell.set_symbol("─").set_style(style);
        }
    }
    if !theme.panel_borders || panel.width < 2 {
        return;
    }
    for (x, joint) in [(panel.x, "├"), (panel.right() - 1, "┤")] {
        if let Some(cell) = buf.cell_mut((x, y)) {
            cell.set_symbol(joint).set_style(style);
        }
    }
}

/// A panel's border is dim gray. The accent outlines the selected tab,
/// not the panel.
pub(super) const fn border_color(theme: &Theme) -> Color {
    theme.colors.faint
}

/// A panel's body inside its border: the rows its tab draws in and the
/// scrollbar on the panel's right border. Lists and info bodies both draw
/// through one, so every tab scrolls the same way.
#[derive(Debug, Clone, Copy)]
pub(super) struct Body {
    /// The panel, whose right border holds the scrollbar
    panel: Rect,
    /// Where the tab's rows go
    rows: Rect,
    /// The row under them a list pins an item to
    pinned: Option<Rect>,
    /// The row over them its search row is on
    search: Option<Rect>,
}

impl Body {
    /// The body of the panel bordered by `panel`, its rows drawn in
    /// `rows`.
    pub(super) const fn new(panel: Rect, rows: Rect) -> Self {
        Self {
            panel,
            rows,
            pinned: None,
            search: None,
        }
    }

    /// This body with the row `pinned` under its rows, where its list's
    /// pinned item goes.
    pub(super) const fn with_pinned(self, pinned: Rect) -> Self {
        Self {
            pinned: Some(pinned),
            ..self
        }
    }

    /// This body with the row `search` over its rows, where its list's
    /// search row goes ([`ListView::search`]).
    pub(super) const fn with_search(self, search: Rect) -> Self {
        Self {
            search: Some(search),
            ..self
        }
    }

    /// Where the list's lines go: its search row, when it has one, and
    /// its rows under it.
    fn lines_area(&self) -> Rect {
        match self.search {
            Some(search) => Rect {
                y: search.y,
                height: self.rows.bottom().saturating_sub(search.y),
                ..self.rows
            },
            None => self.rows,
        }
    }

    /// The body of a single-line list in the panel bordered by `panel`,
    /// its `rows` cut to those that fit at the list pitch (see
    /// [`App::list_rows`]): a terminal keeps them all.
    pub(super) fn list(app: &mut App, panel: Rect, rows: Rect) -> Self {
        Self::new(panel, app.list_rows(panel, rows))
    }

    /// The body of an info document in the panel bordered by `panel`: its
    /// lines are single-line list rows, so at a taller pitch its section
    /// headers and lines are as tall as every list's rows (see
    /// [`Self::list`]); a terminal keeps them all.
    pub(super) fn document(app: &mut App, panel: Rect, rows: Rect) -> Self {
        Self::list(app, panel, rows)
    }

    /// The body of a list whose items take `item_rows` rows each, such as
    /// a channel's MEMBERS, HISTORY and TASKS, its `rows` cut to the whole
    /// items that fit at the list pitch (see [`App::list_items`]): a
    /// terminal keeps them all. `item_rows` is the pitch an item counts
    /// as, so lists that share a panel and pass the same count draw their
    /// rows equally tall; a TASKS title that wraps past it still fits.
    pub(super) fn items(app: &mut App, (panel, rows): (Rect, Rect), item_rows: usize) -> Self {
        let item_rows = u16::try_from(item_rows).unwrap_or(1);
        Self::new(panel, app.list_items(panel, rows, item_rows))
    }

    /// Where the rows are drawn.
    pub(super) const fn rows(&self) -> Rect {
        self.rows
    }

    /// Rows that fit.
    pub(super) fn visible(&self) -> usize {
        usize::from(self.rows.height)
    }

    /// Columns of a row.
    pub(super) fn width(&self) -> usize {
        usize::from(self.rows.width)
    }

    /// Columns of a document's lines, inside the side padding.
    pub(super) fn text_width(&self) -> usize {
        usize::from(pad_sides(self.rows).width)
    }

    /// Draw `lines`, the rows on screen from `view.first` on, then the
    /// scrollbar for `view`.
    pub(super) fn draw(
        &self,
        frame: &mut Frame,
        lines: &[Line<'_>],
        view: ScrollView,
        theme: &Theme,
    ) {
        crate::view::draw_lines(frame.buffer_mut(), self.rows, lines);
        render_scrollbar(frame, self.panel, self.rows, view, theme);
    }

    /// Draw `list`, what `tab` shows, then the scrollbar and the pinned
    /// item on its row, and hand the list to a front end that draws the
    /// panels' lists. The scrollbar counts the list's rows.
    pub(super) fn draw_list(
        &self,
        frame: &mut Frame,
        app: &mut App,
        (tab, list): (PaneTab, ListView),
        theme: &Theme,
    ) {
        let scroll = ScrollView {
            total: list.total,
            visible: self.visible(),
            first: list.first,
        };
        self.draw_rows(frame, app, (tab, list), scroll, theme);
    }

    /// [`Self::draw_list`] with the scrollbar counting `scroll`, for a
    /// list whose rows take more than one line, or that scrolls by item.
    /// The list's chevrons and buttons follow the app's icons
    /// ([`ListView::with_icons`]), here for every list at once.
    pub(super) fn draw_rows(
        &self,
        frame: &mut Frame,
        app: &mut App,
        (tab, list): (PaneTab, ListView),
        scroll: ScrollView,
        theme: &Theme,
    ) {
        let list = list.with_icons(app.host_icons());
        let area = self.lines_area();
        let lines = list.lines(self.rows.width, theme);
        crate::view::draw_lines(frame.buffer_mut(), area, &lines);
        render_scrollbar(frame, self.panel, self.rows, scroll, theme);
        let heads = list.heading_lines(usize::from(area.height));
        app.shape_list_band(area, heads, self.pinned);
        // Every collapsible of every list, so a front end animates it: its
        // lines count from the rows, under the search row.
        let folds = list.fold_rows(self.visible());
        let scope = (std::mem::discriminant(&tab), tab.label());
        app.note_list_folds(scope, self.rows, &folds);
        if let Some(row) = self.pinned {
            if let Some(line) = list.pinned_line(row.width, theme) {
                frame.render_widget(Paragraph::new(line), row);
            }
        }
        app.show_pane_view(PaneView {
            tab,
            panel: self.panel,
            rows: area,
            pinned: self.pinned,
            body: BodyView::List(Box::new(list)),
        });
    }

    /// Draw `lines`, the info document `doc` that `tab` shows laid out
    /// [`Body::text_width`] columns wide, from line `first` (which the tab
    /// keeps inside it), inside the side padding, then the scrollbar, and
    /// hand the document to a front end that draws the panels. A body made
    /// by [`Body::document`] has its band at the list pitch already.
    pub(super) fn draw_doc(
        &self,
        frame: &mut Frame,
        app: &mut App,
        (tab, first): (PaneTab, usize),
        (lines, doc): (Vec<Line<'_>>, InfoDoc),
        theme: &Theme,
    ) {
        self.draw_document(frame, lines, first, theme);
        app.show_pane_view(PaneView {
            tab,
            panel: self.panel,
            rows: self.rows,
            pinned: None,
            body: BodyView::Document(DocView { doc, first }),
        });
    }

    /// Draw a whole info document, `lines` [`Body::text_width`] columns
    /// wide, from line `first` (which the tab keeps inside it), inside the
    /// side padding.
    pub(super) fn draw_document(
        &self,
        frame: &mut Frame,
        lines: Vec<Line<'_>>,
        first: usize,
        theme: &Theme,
    ) {
        let view = ScrollView {
            total: lines.len(),
            visible: self.visible(),
            first,
        };
        let shown: Vec<Line<'_>> = lines.into_iter().skip(first).take(view.visible).collect();
        frame.render_widget(Paragraph::new(shown), pad_sides(self.rows));
        render_scrollbar(frame, self.panel, self.rows, view, theme);
    }
}

/// How much of a panel's list is on screen.
#[derive(Debug, Clone, Copy)]
pub(super) struct ScrollView {
    /// Rows in the whole list
    pub total: usize,
    /// Rows that fit on screen
    pub visible: usize,
    /// First row on screen
    pub first: usize,
}

/// A scrollbar on `panel`'s right border, beside the `rows` a list is drawn
/// in, when the list is longer than fits: a `muted` thumb on a track of
/// the border's color. A list that fits keeps the plain border. With the
/// panels' borders off there is no track, only the thumb.
pub(super) fn render_scrollbar(
    frame: &mut Frame,
    panel: Rect,
    rows: Rect,
    view: ScrollView,
    theme: &Theme,
) {
    let Some(column) = scrollbar_track(panel, rows, view) else {
        return;
    };
    let border = border_color(theme);
    let thumb = theme.colors.muted;
    // Positions run from 0 to the last first row, so the thumb reaches the
    // bottom of the track when the list's last row is on screen.
    let mut state = ScrollbarState::new(view.total - view.visible + 1)
        .position(view.first)
        .viewport_content_length(view.visible);
    let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
        .begin_symbol(None)
        .end_symbol(None)
        .track_symbol(theme.panel_borders.then_some("│"))
        .track_style(Style::default().fg(border))
        .thumb_symbol("┃")
        .thumb_style(Style::default().fg(thumb));
    frame.render_stateful_widget(scrollbar, column, &mut state);
}

/// The column [`render_scrollbar`] draws on, when it draws one.
pub(super) fn scrollbar_track(panel: Rect, rows: Rect, view: ScrollView) -> Option<Rect> {
    (view.total > view.visible && panel.width > 0 && rows.height > 0).then(|| Rect {
        x: panel.x + panel.width - 1,
        y: rows.y,
        width: 1,
        height: rows.height,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    #[test]
    fn a_body_fills_its_rows_and_keeps_blank_columns_for_text() {
        let inner = Rect::new(1, 1, 20, 6);
        assert_eq!(pad_sides(inner), Rect::new(3, 1, 16, 6));
        let narrow = Rect::new(1, 1, 4, 6);
        assert_eq!(pad_sides(narrow), narrow, "no columns to spare");

        let body = Body::new(Rect::new(0, 0, 22, 8), inner);
        assert_eq!(body.rows(), inner, "rows meet the borders");
        assert_eq!(body.visible(), 6);
        assert_eq!(body.width(), 20);
        assert_eq!(body.text_width(), 16);
    }

    /// The rows of a 30x6 panel with a document `lines` long drawn from
    /// line `first`.
    fn document(lines: usize, first: usize) -> Vec<String> {
        let theme = Theme::cyber();
        let mut terminal = Terminal::new(TestBackend::new(30, 6)).expect("test terminal");
        terminal
            .draw(|frame| {
                let panel = frame.area();
                let inner = render_body_block(frame, panel, false, &theme).unwrap();
                let body = Body::new(panel, inner);
                let lines = (0..lines)
                    .map(|n| Line::from(format!("line {n}")))
                    .collect();
                body.draw_document(frame, lines, first, &theme);
            })
            .expect("draw");
        let buffer = terminal.backend().buffer();
        (0..6)
            .map(|y| (0..30).map(|x| buffer[(x, y)].symbol()).collect())
            .collect()
    }

    fn right_border(rows: &[String]) -> String {
        rows[1..5]
            .iter()
            .filter_map(|row| row.chars().last())
            .collect()
    }

    #[test]
    fn a_document_sits_inside_the_side_padding_and_scrolls_when_longer_than_its_body() {
        let rows = document(10, 2);
        assert!(rows[1].starts_with("│  line 2"), "{rows:?}");
        assert!(rows[4].starts_with("│  line 5"), "no hint row: {rows:?}");
        assert!(right_border(&rows).contains('┃'), "{rows:?}");

        let rows = document(2, 0);
        assert_eq!(
            right_border(&rows),
            "││││",
            "a document that fits: {rows:?}"
        );
    }
}
