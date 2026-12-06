//! The right-click menu: one component for every menu a right click (or
//! a click on a row that has one) opens, so they all look and behave the
//! same. A front end hands it the rows to show and where the pointer was;
//! what each row does stays the caller's.
//!
//! The component is self-contained: [`look`] holds how it looks,
//! [`layout`] where it goes and what is under the pointer, and this
//! module its rows, keys and drawing. Anything can open one: hand
//! [`place_menu`] the rows and the cell clicked, [`render_menu`] the area
//! it gave, and find the row under the pointer with [`row_at`].
//!
//! The menu is a card just below and right of the cell clicked, moved up
//! or left to stay on screen ([`place_menu`]), framed and filled as the
//! popup cards are ([`look`]). Its rows are drawn like list rows in the
//! two list grays: a label in the first tier, what it says beside it in
//! the second, and the highlighted row, under the pointer or the
//! keyboard cursor, lit full bleed, across the frame's sides too. A row that opens a submenu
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
//! Every row keeps [`look::PAD`] blank columns from each side of the
//! frame and a label [`look::MARK_GAP`] from the submenu mark; the inside
//! is at least [`look::MIN_WIDTH`] columns. On a screen too narrow for
//! that the menu falls back to the tight spacing, and only then cuts a
//! label with `…` (`fit.rs`). Labels themselves never end in `…`, so one
//! seen there was cut.
//!
//! ```text
//!  ╭────────────────────────╮
//!  │  Rename                │
//!  │  Move to group      ›  │
//!  │  Remove group          │
//!  ╰────────────────────────╯
//! ```

use crate::themes::Theme;
use crate::zui_look::{cell_lines, frame as zui_frame, lines as zui_lines};
use aura_ui::icon::Icon;
use ratatui::{
    layout::Rect,
    style::Style,
    text::{Line, Span},
    Frame,
};

mod dropdown;
mod fit;
pub mod layout;
pub mod look;
#[cfg(test)]
mod tests;

pub use dropdown::Dropdown;
pub use layout::{place_hosted_menu, place_menu, place_submenu, row_at, row_y};

/// What of a menu the front end draws itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MenuHosting {
    /// The submenu mark: the icon's private-use character
    pub icons: bool,
    /// The frame: the popup edges' private-use characters, which the
    /// front end paints as a thin border with rounded corners
    pub frame: bool,
}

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

/// The lines of a menu of `rows` laid into `inner` columns inside its
/// frame, row `selected` lit across, the submenu mark the icon's
/// private-use character when the front end draws `icons`
/// ([`Icon::hosted`]). Each line is `inner` columns wide; a label is cut
/// with `…` only when `inner` cannot hold it even at the tight spacing.
#[must_use]
pub fn menu_lines(
    rows: &[MenuRow],
    inner: usize,
    (selected, icons): (usize, bool),
    theme: &Theme,
) -> Vec<Line<'static>> {
    let spacing = fit::spacing(rows, inner);
    let mark = Icon::Submenu.glyph(icons);
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let words = fit::fit_row(row, inner, spacing, mark);
            let state = (index == selected && !row.disabled, row.disabled);
            row_line(theme, words, state)
        })
        .collect()
}

/// A row of a menu, lit when it is the highlighted one: its label in the
/// list's first tier, then `rest` in the second; both in `faint` when it
/// is disabled.
fn row_line(theme: &Theme, (label, rest): (String, String), state: (bool, bool)) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            label,
            look::row_style(theme, theme.colors.list_primary, state),
        ),
        Span::styled(
            rest,
            look::row_style(theme, theme.colors.list_secondary, state),
        ),
    ])
}

/// Draw a menu of `rows` in `area`, row `selected` lit, over whatever
/// was drawn there; what `hosting` says the front end draws, its own.
/// The card is the popup's ([`super::popup`]), its rows drawn through
/// zui's line bridge, and the lit row runs over the frame's sides.
pub fn render_menu(
    frame: &mut Frame,
    area: Rect,
    rows: &[MenuRow],
    (selected, hosting): (usize, MenuHosting),
    theme: &Theme,
) {
    let buf = frame.buffer_mut();
    super::popup::draw_card(buf, area, hosting.frame, theme);
    let inside = zui_frame::inner(area);
    let lines = menu_lines(
        rows,
        usize::from(inside.width),
        (selected, hosting.icons),
        theme,
    );
    zui_lines::draw(buf, inside, &lines);
    // Full bleed: the highlight runs over the frame's sides.
    let lit = rows.get(selected).is_some_and(|row| !row.disabled);
    let y = row_y(area, selected);
    if lit && y + 1 < area.bottom() {
        let look = Style::default().bg(look::highlight(theme));
        for x in [area.x, area.right().saturating_sub(1)] {
            cell_lines::ground(buf, Rect::new(x, y, 1, 1), look);
        }
    }
}
