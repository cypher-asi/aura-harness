//! What every panel is drawn in: its bordered body block, the padding
//! inside the border, the [`Body`] that holds the tab's rows and the
//! scrollbar on its right border.
//!
//! The chrome is drawn through zui: `view.rs` places its nodes (frames,
//! rules, joints, the scrollbar) in a [`Scene`] over the cells it worked
//! out, `style.rs` holds its look, and the scene paints them with the
//! cell painter. A body's rows are lines of runs drawn by the line
//! bridge (`aura_ui_widgets::zui_look::lines`).
//!
//! A panel's rows start on the first row under its top border and run to
//! the last row above its bottom border. Its headings and text keep
//! [`PAD_SIDE`] blank columns inside each side. A list's rows run from
//! one border to the other, so a selected or hovered row's fill meets
//! them, and keep their own blank at the left
//! ([`ROW_INSET`](crate::components::ROW_INSET)), as do the heads over
//! the columns of a list.

use crate::app::scrollbar::{ScrollTarget, ScrollbarArea};
use crate::components::scrollbar::{draw_list_scrollbar, ScrollbarLook};
use crate::components::{InfoDoc, ROW_INSET};
use crate::view::{BodyView, DocView, ListView, PaneView};
use crate::{App, PaneTab, Theme};
use aura_ui_widgets::zui_look::lines;
use ratatui::{layout::Rect, style::Color, text::Line, Frame};

mod scene;
mod style;
mod view;

pub(in crate::renderer) use scene::Scene;
pub(in crate::renderer) use view::{body_block, join_above, stacked_block};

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
    block.draw(frame.buffer_mut(), area, theme);
    (inner.height > 0).then_some(inner)
}

/// Draw a rule across `inner`, the inside of the panel bordered by
/// `panel`, on its row `y` ([`view::draw_divider`]).
pub(super) fn render_divider(
    frame: &mut Frame,
    (panel, inner): (Rect, Rect),
    y: u16,
    theme: &Theme,
) {
    view::draw_divider(frame.buffer_mut(), (panel, inner), y, theme);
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

    /// [`Self::draw`] for the list `tab` shows, whose scrollbar the
    /// pointer drags (see [`Self::note_scrollbar`]).
    pub(super) fn draw_tab(
        &self,
        frame: &mut Frame,
        app: &mut App,
        (tab, lines): (PaneTab, &[Line<'_>]),
        view: ScrollView,
        theme: &Theme,
    ) {
        self.draw(frame, lines, view, theme);
        self.note_scrollbar(frame, app, tab, view);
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
    ) -> Vec<Line<'static>> {
        let list = list.with_icons(app.host_icons());
        let area = self.lines_area();
        let lines = list.lines(self.rows.width, theme);
        crate::view::draw_lines(frame.buffer_mut(), area, &lines);
        render_scrollbar(frame, self.panel, self.rows, scroll, theme);
        self.note_scrollbar(frame, app, tab, scroll);
        let heads = list.heading_lines(usize::from(area.height));
        app.shape_list_band(area, heads, self.pinned);
        // Every collapsible of every list, so a front end animates it: its
        // lines count from the rows, under the search row.
        let folds = list.fold_rows(self.visible());
        let scope = (std::mem::discriminant(&tab), tab.label());
        app.note_list_folds(scope, self.rows, &folds);
        if let Some(row) = self.pinned {
            if let Some(line) = list.pinned_line(row.width, theme) {
                lines::draw(frame.buffer_mut(), row, &[line]);
            }
        }
        app.show_pane_view(PaneView {
            tab,
            panel: self.panel,
            rows: area,
            pinned: self.pinned,
            body: BodyView::List(Box::new(list)),
        });
        lines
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
        let lines_len = lines.len();
        self.draw_document(frame, lines, first, theme);
        let view = ScrollView {
            total: lines_len,
            visible: self.visible(),
            first,
        };
        self.note_scrollbar(frame, app, tab, view);
        app.show_pane_view(PaneView {
            tab,
            panel: self.panel,
            rows: self.rows,
            pinned: None,
            body: BodyView::Document(DocView { doc, first }),
        });
    }

    /// Hand the pointer the scrollbar [`render_scrollbar`] drew for
    /// `view`, if it drew one, to drag `tab`'s rows by (see
    /// `app::scrollbar`). Its track is the panel's right border, and the
    /// blank column every row leaves before it takes hold of it too.
    pub(super) fn note_scrollbar(
        &self,
        frame: &mut Frame,
        app: &mut App,
        tab: PaneTab,
        view: ScrollView,
    ) {
        let Some(track) = scrollbar_track(self.panel, self.rows, view) else {
            return;
        };
        let bar = ScrollbarArea {
            target: ScrollTarget::Panel(tab),
            track,
            total: view.total,
            visible: view.visible,
            first: view.first,
            last: view.total.saturating_sub(view.visible),
            open: track.height,
            margin: u16::try_from(ROW_INSET).unwrap_or(1),
        };
        app.note_panel_scrollbar(bar, frame.buffer_mut());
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
        lines::draw(frame.buffer_mut(), pad_sides(self.rows), &shown);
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
/// the border's color (`components::scrollbar`). A list that fits keeps
/// the plain border. With the panels' borders off there is no track,
/// only the thumb.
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
    let look = ScrollbarLook {
        track: theme.panel_borders.then_some(theme.colors.faint),
        thumb: theme.colors.muted,
    };
    let shown = (view.total, view.visible, view.first);
    draw_list_scrollbar(frame.buffer_mut(), column, shown, look);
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
mod tests;
