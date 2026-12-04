//! The search row at the top of a side panel's list: one line on the
//! columns every list row uses, the search icon in the icon column, then
//! what is typed where names start, and the list's `+` at the right end
//! when the list makes something new.
//!
//! ```text
//!  ⌕  Search channels              +
//!  ⌕  zo█                          +
//! ```
//!
//! - Empty and not being typed into, it shows its placeholder, muted.
//! - Being typed into ([`SearchField::focused`]), the query is drawn in the
//!   item gray with the cell at the caret lit, as a heading being renamed
//!   draws its name ([`super::HeadingEdit`]), scrolled so the caret stays
//!   in view.
//! - The `+` is the small [`Button`] of [`Icon::Add`] a project row ends
//!   in, lit under the pointer. [`SearchField::button_columns`] says where
//!   it falls, so a click is hit-tested on the cells drawn.

use super::button::{Button, ButtonContent};
use super::icon_view::IconView;
use super::list_heading::{caret_on_boundary, split_at_caret};
use super::list_row::{as_content, icon_lead, StatusIcon};
use super::text_selection::selected_spans;
use crate::design::{self, ButtonSize, IconSize, NAME_COLUMN};
use crate::themes::Theme;
use aura_ui::icon::Icon;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

#[cfg(test)]
mod tests;

/// A list's search row.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchField {
    /// What it says while nothing is typed, such as "Search channels"
    pub placeholder: String,
    /// What is typed
    pub query: String,
    /// The caret, a byte offset into `query` on a char boundary
    pub caret: usize,
    /// Keys go to it: the caret is drawn
    pub focused: bool,
    /// The selected bytes of `query` (Ctrl+A), in the selection's colors
    pub selection: Option<Range<usize>>,
    /// The `+` at its right end, for a list that makes something new
    pub add: Option<Button>,
    /// Icons are the private-use characters a front end that draws icons
    /// draws itself ([`Icon::hosted`])
    pub icons: bool,
}

impl SearchField {
    /// An empty field showing `placeholder`, with no `+`.
    #[must_use]
    pub fn new(placeholder: impl Into<String>) -> Self {
        Self {
            placeholder: placeholder.into(),
            ..Self::default()
        }
    }

    /// The same field holding `query`, its caret at byte `caret`, being
    /// typed into when `focused`.
    #[must_use]
    pub fn with_query(mut self, query: impl Into<String>, caret: usize, focused: bool) -> Self {
        self.query = query.into();
        self.caret = caret;
        self.focused = focused;
        self
    }

    /// The same field with the bytes `selection` of its query selected.
    #[must_use]
    pub fn with_selection(mut self, selection: Option<Range<usize>>) -> Self {
        self.selection = selection;
        self
    }

    /// The same field ending in the list's `+`, lit when `hovered`.
    #[must_use]
    pub fn with_add(mut self, hovered: bool) -> Self {
        self.add = Some(add_button().with_hover(hovered));
        self
    }

    /// The same field with its icons drawn by the front end when `icons`.
    #[must_use]
    pub const fn with_icons(mut self, icons: bool) -> Self {
        self.icons = icons;
        self
    }

    /// The columns of a row `width` wide its `+` is drawn in, when it has
    /// one and there is room for it beside the name column.
    #[must_use]
    pub fn button_columns(&self, width: usize) -> Option<Range<usize>> {
        let button = self.add.as_ref()?;
        // Flush with the border, its padding the row's inset, as a
        // project row's `+` is, so the two line up.
        let start = width.checked_sub(button.width())?;
        let end = width;
        (start > NAME_COLUMN).then_some(start..end)
    }

    /// The row, `width` columns wide.
    #[must_use]
    pub fn line(&self, width: usize, theme: &Theme) -> Line<'static> {
        let fill = Style::default();
        let icon = IconView::new(Icon::Search, IconSize::Small, design::icon_color(theme));
        let mut spans = icon_lead(StatusIcon::new(&icon.text(self.icons), icon.color), fill);
        let button = self.button_columns(width).and(self.add.as_ref());
        let end_room = button.map_or(0, |button| 1 + button.width());
        let room = width.saturating_sub(NAME_COLUMN + end_room).max(1);
        spans.extend(self.text_spans(room, theme));
        if let Some(button) = button {
            let used: usize = spans.iter().map(Span::width).sum();
            let gap = width.saturating_sub(used + button.width());
            spans.push(Span::styled(" ".repeat(gap), fill));
            spans.push(button.span(theme, self.icons, fill));
        }
        let used: usize = spans.iter().map(Span::width).sum();
        spans.push(Span::styled(" ".repeat(width.saturating_sub(used)), fill));
        Line::from(spans)
    }

    /// What is typed, in `room` columns: the placeholder while empty and
    /// not typed into, the query with the caret's cell lit while typed
    /// into, else the query.
    fn text_spans(&self, room: usize, theme: &Theme) -> Vec<Span<'static>> {
        let text = design::item_text(theme);
        if self.focused {
            let caret = caret_on_boundary(&self.query, self.caret);
            let (before, under, after) = split_at_caret(&self.query, caret, room);
            let lit = Style::default()
                .fg(theme.colors.background)
                .bg(theme.colors.foreground);
            let selection = self.selection.as_ref();
            let at = caret - before.len();
            let after_at = caret + under.len().min(self.query.len() - caret);
            let mut spans = selected_spans(&before, at, selection, text, theme);
            spans.push(Span::styled(under, lit));
            spans.extend(selected_spans(&after, after_at, selection, text, theme));
            return spans;
        }
        if self.query.is_empty() {
            let muted = as_content(theme, Style::default().fg(theme.colors.muted));
            return vec![Span::styled(cut(&self.placeholder, room), muted)];
        }
        vec![Span::styled(cut(&self.query, room), text)]
    }
}

/// The `+` a list that makes something new ends its search row in.
#[must_use]
pub const fn add_button() -> Button {
    Button::new(ButtonContent::Icon(Icon::Add), ButtonSize::Small)
}

/// `text` cut to `room` columns.
fn cut(text: &str, room: usize) -> String {
    if UnicodeWidthStr::width(text) <= room {
        return text.to_owned();
    }
    super::list_row::truncate_record_info(text, room)
}
