//! The list drawers above the chat's input: the to-do drawer and the
//! queued-messages panel, drawn the same way.
//!
//! ```text
//! │ ▾  TO-DO  3 active · 2 done      +4 more   ⤢   —  │
//! │ ◐  Fix the redirect                               │
//! │    FEN6 · working 4m                              │
//! │ ☐  Run the tests                                  │
//! │    Pending                                        │
//! ```
//!
//! A header row, a foldable [`ListHeading`]: the fold chevron in the icon
//! column, the drawer's name in capitals and its counts after it, then at
//! the right, each a small [`Button`] a [`BUTTON_GAP`](crate::design::BUTTON_GAP)
//! from the next, `+N more` while items are left out (a click expands the
//! drawer, up to [`MAX_LOADED_ROWS`] rows) and the drawer's buttons, its
//! fold toggle last. Under it the
//! items, two rows each: the first
//! in the item's own style (`list_primary` unless its state has a color of
//! its own), the second a muted detail under its text. The item under the
//! pointer, or the one the keyboard is on, fills both rows with the
//! hover or selection color, as MEMBERS does. Expanded, a drawer takes
//! its first view back by `less` in the `+N more` slot ([`Toggle::Less`],
//! the to-do drawer: the same cell, centred in the columns `+N more`
//! took, so nothing beside it moves) or by a `Show less` row
//! ([`show_less_line`]) under the items (the queued-messages panel).
//!
//! The header, and the fold rows under the items ("Finished to-dos",
//! `Show less`), fill with `surface_hover` while the pointer is anywhere
//! on them ([`Header::hovered`]), as every hovered heading does. A drawer
//! is measured at the list pitch ([`DockPitch`]): on a front end that
//! draws lists taller than the grid its header and fold rows are
//! single-line rows and its items' lines are at the two-line pitch, and
//! it records itself as a band (`App::dock_band`).
//!
//! Each drawer says what its items are and does what a click asks; the
//! drawing and the hit areas are this module's. [`Header::draw`] also
//! records the drawer as a collapsible ([`crate::FoldControl`]) with how
//! far it is open, so a front end animates whatever its buttons do.

mod pitch;

pub(crate) use pitch::DockPitch;

use super::text::display_width;
use crate::components::{icon_lead, Button, ButtonContent, ListHeading, StatusIcon};
use crate::design::{ButtonSize, NAME_COLUMN, ROW_INSET};
use crate::{App, FoldControl, FoldExtent, FoldKey, Icon, Theme};
use ratatui::{
    layout::{Position, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};

/// Rows an item takes: its first line, then its detail.
pub(crate) const ITEM_ROWS: usize = 2;

/// Most rows a drawer takes once `+N more` expanded it, its `Show less`
/// row included, so the chat above stays usable.
pub(crate) const MAX_LOADED_ROWS: usize = 20;

/// What the row that takes an expanded drawer back to its first view
/// says.
pub(crate) const SHOW_LESS: &str = "Show less";

/// What the header's toggle reads once `+N more` expanded a drawer.
pub(crate) const LESS: &str = "less";

/// What `+N more` reads in a header.
pub(crate) fn more_label(hidden: usize) -> String {
    format!("+{hidden} more")
}

/// What the header's `+N more` slot holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Toggle {
    /// `+N more`: N items left out, a click expands the drawer
    More(usize),
    /// `less`, centred in the columns `+N more` takes with this N, so
    /// the slot keeps its cell: a click takes the drawer back
    Less(usize),
}

impl Toggle {
    /// The small button it draws, lit or not.
    fn button(self, hovered: bool) -> Button {
        let button = match self {
            Self::More(hidden) => {
                Button::new(ButtonContent::Label(more_label(hidden)), ButtonSize::Small)
            }
            Self::Less(hidden) => {
                Button::new(ButtonContent::Label(LESS.to_owned()), ButtonSize::Small)
                    .with_content_width(display_width(&more_label(hidden)))
            }
        };
        button.with_hover(hovered)
    }
}

/// `Show less`, in the column where the items' text starts, `muted` as
/// `+N more` is and `foreground` under the pointer.
pub(crate) fn show_less_line(hovered: bool, theme: &Theme) -> Line<'static> {
    let color = if hovered {
        theme.colors.foreground
    } else {
        theme.colors.muted
    };
    let mut spans = icon_lead(StatusIcon::new("", color), Style::default());
    spans.push(Span::styled(SHOW_LESS, Style::default().fg(color)));
    Line::from(spans)
}

/// Blanks the heading leaves between its label and its detail.
const DETAIL_GAP: usize = 2;

/// A small icon button, lit while the pointer is on it.
pub(crate) fn icon_button(icon: Icon, hovered: bool) -> Button {
    Button::new(ButtonContent::Icon(icon), ButtonSize::Small).with_hover(hovered)
}

/// The fold toggle's button: `+` to open a folded drawer, `—` to fold an
/// open one.
pub(crate) fn fold_button(open: bool, hovered: bool) -> Button {
    icon_button(if open { Icon::Subtract } else { Icon::Add }, hovered)
}

/// A drawer's header, a foldable [`ListHeading`]: the chevron, `label`
/// in capitals and its `detail` (the counts) at the left; at the right
/// `+N more` (or `less`) when `more` is set, then each of `buttons`.
pub(crate) struct Header {
    /// What the heading reads, drawn in capitals
    pub(crate) label: &'static str,
    /// Whether the drawer is open
    pub(crate) open: bool,
    /// Words after the label
    pub(crate) detail: Vec<Span<'static>>,
    /// What the `+N more` slot holds, and whether the pointer is on it
    pub(crate) more: Option<(Toggle, bool)>,
    /// The drawer's buttons, left to right
    pub(crate) buttons: Vec<Button>,
    /// Whether the front end draws the icons itself
    pub(crate) hosted: bool,
    /// Whether the pointer is on its row, which fills it as every
    /// hovered heading is filled
    pub(crate) hovered: bool,
}

/// Where a header's clickable parts went, in columns from its start, as
/// `(first column, width)`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct HeaderCells {
    /// The `+N more` slot's cell, `less` or `+N more` alike
    pub(crate) more: Option<(u16, u16)>,
    /// Each button's cell, left to right; none when they don't fit
    pub(crate) buttons: Vec<(u16, u16)>,
}

impl Header {
    /// The heading it draws.
    fn heading(&self) -> ListHeading {
        let mut actions = Vec::with_capacity(self.buttons.len() + 1);
        if let Some((toggle, hovered)) = self.more {
            actions.push(toggle.button(hovered));
        }
        actions.extend(self.buttons.iter().cloned());
        ListHeading::foldable(self.label, self.open)
            .with_icons(self.hosted)
            .with_hover(self.hovered)
            .with_detail(self.detail.clone())
            .with_actions(actions)
    }

    /// Columns left after the detail in a header `width` wide, the gap
    /// before the buttons and the inset after them kept.
    pub(crate) fn room_after_detail(&self, width: u16) -> usize {
        let heading = self.heading();
        let buttons = heading.actions_width();
        let end = if buttons == 0 {
            0
        } else {
            1 + buttons + ROW_INSET
        };
        usize::from(width).saturating_sub(
            NAME_COLUMN + display_width(self.label) + DETAIL_GAP + used(&self.detail) + end,
        )
    }

    /// The header's line, `width` columns wide, and where its parts are.
    pub(crate) fn line(self, width: u16, theme: &Theme) -> (Line<'static>, HeaderCells) {
        let heading = self.heading();
        let mut columns = heading
            .action_columns(usize::from(width))
            .into_iter()
            .map(|range| (column(range.start), column(range.len())));
        let mut cells = HeaderCells::default();
        if self.more.is_some() {
            cells.more = columns.next();
        }
        cells.buttons = columns.collect();
        (heading.title(usize::from(width), theme), cells)
    }

    /// Draw the header on `row`, the drawer being `extent` open, and
    /// record it as a collapsible ([`crate::FoldControl`]) clicked anywhere
    /// on its row, so a front end animates whatever its fold toggle,
    /// `+N more`, `less` or other buttons do to the drawer. Returns where
    /// its parts went, as [`Self::line`].
    pub(crate) fn draw(
        self,
        frame: &mut Frame,
        app: &mut App,
        (row, extent): (Rect, FoldExtent),
        theme: &Theme,
    ) -> HeaderCells {
        let label = self.label;
        let (line, cells) = self.line(row.width, theme);
        frame.render_widget(Paragraph::new(line), row);
        note_drawer_hit(app, label, (row, row), extent);
        cells
    }
}

/// Record `hit` as more of the drawer reading `label`, whose header is on
/// `header`, `extent` open: a click there, as on `Show less`, may change
/// how far the drawer is open.
pub(crate) fn note_drawer_hit(
    app: &mut App,
    label: &str,
    (header, hit): (Rect, Rect),
    extent: FoldExtent,
) {
    app.note_fold_control(FoldControl {
        key: FoldKey::new(DRAWERS, label, 0),
        hit,
        anchor: Position::new(header.x, header.y),
        extent,
    });
}

/// The scope of the drawers' fold keys: none is in a panel's tab.
const DRAWERS: &str = "drawer";

/// The header's columns `(x, width)` on `header`'s row, as a cell.
pub(crate) fn cell_at(header: Rect, (x, width): (u16, u16)) -> Rect {
    Rect {
        x: header.x + x,
        width,
        ..header
    }
}

/// Columns `spans` take.
pub(crate) fn used(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|span| display_width(&span.content)).sum()
}

fn column(at: usize) -> u16 {
    u16::try_from(at).unwrap_or(u16::MAX)
}

/// Draw an item's `first` row and its `detail` row on `area`'s rows
/// from its top, those that fit above `bottom`, both on the item's
/// background. Returns where it went: `None` when nothing of it fit.
pub(crate) fn draw_item(
    frame: &mut Frame,
    area: Rect,
    (first, detail): (Line<'static>, Line<'static>),
    bg: Option<Color>,
    bottom: u16,
) -> Option<Rect> {
    let mut y = area.y;
    for line in [first, detail] {
        if y >= bottom {
            break;
        }
        let row = Rect {
            y,
            height: 1,
            ..area
        };
        let paragraph = Paragraph::new(line);
        let paragraph = match bg {
            Some(bg) => paragraph.style(Style::default().bg(bg)),
            None => paragraph,
        };
        frame.render_widget(paragraph, row);
        y += 1;
    }
    (y > area.y).then(|| Rect {
        height: y - area.y,
        ..area
    })
}

#[cfg(test)]
mod tests;
