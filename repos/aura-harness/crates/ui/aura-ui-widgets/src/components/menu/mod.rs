//! The right-click menu: one component for every menu a right click (or
//! a click on a row that has one) opens, so they all look and behave the
//! same. A front end hands it the rows to show and where the pointer was;
//! what each row does stays the caller's.
//!
//! The menu is a bordered box just below and right of the cell clicked,
//! moved up or left to stay on screen ([`place_menu`]). Its rows are drawn
//! like list rows in the two list grays: a label in the first tier, what
//! it says beside it in the second, and the highlighted row, under the
//! pointer or the keyboard cursor, lit across. A row that opens a submenu
//! ends in [`Icon::Submenu`] (`›` in a terminal, Carbon's chevron where the
//! front end draws icons itself, in the same cell); its submenu is a second
//! box with its first entry on that row, right of the menu or left of it
//! when there is no room on the right ([`place_submenu`]).
//!
//! Up and Down move the highlight, wrapping at the ends, Home and End
//! jump to the first and last row ([`step`]); the pointer finds its row
//! with [`row_at`]. A disabled row ([`MenuRow::disabled`]) reads in
//! `faint`, is never lit and is passed over by the keys ([`step_over`]):
//! a menu shows every action it has, and which of them apply.
//!
//! ```text
//!  ┌──────────────────────┐
//!  │ Rename…              │
//!  │ Move to group      › │
//!  │ Remove group         │
//!  └──────────────────────┘
//! ```

use super::{fill_style, popup_block, CellState};
use crate::themes::Theme;
use aura_ui::icon::Icon;
use ratatui::{
    layout::{Position, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Clear, Paragraph},
    Frame,
};
use unicode_width::UnicodeWidthStr;

mod dropdown;
#[cfg(test)]
mod tests;

pub use dropdown::Dropdown;

/// Blank space on each side of a label.
const GUTTER: &str = " ";
/// Least space between a label and the submenu mark ([`Icon::Submenu`]).
const MARK_GAP: usize = 2;

/// One row of a menu or submenu.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MenuRow {
    /// What it reads, in the list's first tier
    pub label: String,
    /// What it says beside the label, in the second tier, such as a
    /// setting's value; empty for none
    pub detail: String,
    /// Whether it opens a submenu, and so ends in [`Icon::Submenu`]
    pub opens_submenu: bool,
    /// Whether it does nothing here: drawn in the theme's `faint`, never
    /// lit, and passed over by the keys ([`step_over`])
    pub disabled: bool,
}

impl MenuRow {
    /// A row reading `label` that runs when picked.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }

    /// A row reading `label` that opens a submenu.
    #[must_use]
    pub fn submenu(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            opens_submenu: true,
            ..Self::default()
        }
    }

    /// A row reading `label`, then `detail` beside it.
    #[must_use]
    pub fn with_detail(label: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: detail.into(),
            ..Self::default()
        }
    }

    /// The row, disabled when `disabled`.
    #[must_use]
    pub const fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Columns its words take, the submenu mark and its gap included.
    fn width(&self) -> usize {
        let mark = if self.opens_submenu { MARK_GAP + 1 } else { 0 };
        self.label.width() + self.detail.width() + mark
    }
}

/// A key that moves a menu's highlight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuStep {
    Up,
    Down,
    First,
    Last,
}

/// The highlight after `step` in a menu of `len` rows, wrapping at the
/// ends.
#[must_use]
pub fn step(selected: usize, len: usize, step: MenuStep) -> usize {
    let last = len.saturating_sub(1);
    match step {
        MenuStep::Up => selected.checked_sub(1).unwrap_or(last),
        MenuStep::Down if selected >= last => 0,
        MenuStep::Down => selected + 1,
        MenuStep::First => 0,
        MenuStep::Last => last,
    }
}

/// The highlight after `step` in a menu of `len` rows, passing over the
/// rows `skip` says are disabled; where every row is, where `step` lands.
#[must_use]
pub fn step_over(
    selected: usize,
    len: usize,
    how: MenuStep,
    skip: impl Fn(usize) -> bool,
) -> usize {
    let on = match how {
        MenuStep::Up | MenuStep::Last => MenuStep::Up,
        MenuStep::Down | MenuStep::First => MenuStep::Down,
    };
    let first = step(selected, len, how);
    let mut at = first;
    for _ in 0..len {
        if !skip(at) {
            return at;
        }
        at = step(at, len, on);
    }
    first
}

/// The row of a menu drawn in `area` at a screen cell, inside the
/// border, when one of its `len` rows is there.
#[must_use]
pub fn row_at(area: Option<Rect>, len: usize, column: u16, row: u16) -> Option<usize> {
    let area = area?;
    let inner = Rect {
        x: area.x + 1,
        y: area.y + 1,
        width: area.width.saturating_sub(2),
        height: area.height.saturating_sub(2),
    };
    if !inner.contains(Position::new(column, row)) {
        return None;
    }
    let index = usize::from(row - inner.y);
    (index < len).then_some(index)
}

/// Columns inside the border of a box holding `rows`.
fn inner_width(rows: &[MenuRow]) -> usize {
    rows.iter().map(MenuRow::width).max().unwrap_or(0) + 2 * GUTTER.len()
}

/// The width and height of a box holding `rows`, kept within `screen`.
fn box_size(screen: Rect, rows: &[MenuRow]) -> (u16, u16) {
    let width = u16::try_from(inner_width(rows) + 2)
        .unwrap_or(u16::MAX)
        .min(screen.width);
    let height = u16::try_from(rows.len() + 2)
        .unwrap_or(u16::MAX)
        .min(screen.height);
    (width, height)
}

/// Where a menu of `rows` opened at `anchor` goes on `screen`: below and
/// right of the cell, moved left to stay on screen, and above the cell
/// when there is no room below.
#[must_use]
pub fn place_menu(anchor: Position, screen: Rect, rows: &[MenuRow]) -> Rect {
    let (width, height) = box_size(screen, rows);
    let x = anchor.x.min(screen.right().saturating_sub(width));
    let below = anchor.y.saturating_add(1);
    let y = if below.saturating_add(height) <= screen.bottom() {
        below
    } else {
        anchor.y.saturating_sub(height).max(screen.y)
    };
    Rect::new(x, y, width, height)
}

/// Where the submenu of `rows` goes beside the menu drawn in `menu`, its
/// first entry on screen row `row`: right of the menu, else left of it,
/// else as far right as it fits, over the menu; moved up to stay on
/// screen.
#[must_use]
pub fn place_submenu(menu: Rect, row: u16, screen: Rect, rows: &[MenuRow]) -> Rect {
    let (width, height) = box_size(screen, rows);
    let x = if menu.right().saturating_add(width) <= screen.right() {
        menu.right()
    } else if menu.x.saturating_sub(screen.x) >= width {
        menu.x - width
    } else {
        screen.right().saturating_sub(width)
    };
    let y = row
        .saturating_sub(1)
        .min(screen.bottom().saturating_sub(height))
        .max(screen.y);
    Rect::new(x, y, width, height)
}

/// The screen row of row `index` of a menu drawn in `area`, for its
/// submenu to start on.
#[must_use]
pub fn row_y(area: Rect, index: usize) -> u16 {
    area.y
        .saturating_add(1)
        .saturating_add(u16::try_from(index).unwrap_or(u16::MAX))
}

/// The lines of a menu of `rows` with row `selected` lit across, the
/// submenu mark the icon's private-use character when the front end draws
/// `icons` ([`Icon::hosted`]).
#[must_use]
pub fn menu_lines(
    rows: &[MenuRow],
    (selected, icons): (usize, bool),
    theme: &Theme,
) -> Vec<Line<'static>> {
    let inner = inner_width(rows);
    let mark = Icon::Submenu.glyph(icons);
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let label = format!("{GUTTER}{}", row.label);
            let rest = if row.opens_submenu {
                let pad = inner.saturating_sub(row.label.width() + 2 * GUTTER.len() + 1);
                format!("{}{mark}{GUTTER}", " ".repeat(pad))
            } else {
                let used = row.label.width() + row.detail.width() + GUTTER.len();
                format!("{}{}", row.detail, " ".repeat(inner.saturating_sub(used)))
            };
            let state = (index == selected && !row.disabled, row.disabled);
            row_line(theme, (label, rest), state)
        })
        .collect()
}

/// A row of a menu, lit across when it is the highlighted one: its label
/// in the list's first tier, then `rest` in the second; both in `faint`
/// when it is disabled.
fn row_line(
    theme: &Theme,
    (label, rest): (String, String),
    (selected, disabled): (bool, bool),
) -> Line<'static> {
    let state = CellState::of(false, selected);
    let style = |fg| {
        let fg = if disabled { theme.colors.faint } else { fg };
        let cell = fill_style(theme, state, Style::default().fg(fg));
        cell.bg.map_or(cell.text, |bg| cell.text.bg(bg))
    };
    Line::from(vec![
        Span::styled(label, style(theme.colors.list_primary)),
        Span::styled(rest, style(theme.colors.list_secondary)),
    ])
}

/// Draw a menu of `rows` in `area`, row `selected` lit, over whatever
/// was drawn there; its submenu marks are the front end's when `icons`.
pub fn render_menu(
    frame: &mut Frame,
    area: Rect,
    rows: &[MenuRow],
    (selected, icons): (usize, bool),
    theme: &Theme,
) {
    let block = popup_block(None, None, theme);
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(menu_lines(rows, (selected, icons), theme)).block(block),
        area,
    );
}
