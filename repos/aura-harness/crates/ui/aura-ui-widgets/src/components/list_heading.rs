//! The heading over a run of list items: one component for every list
//! heading, so they all look and behave the same.
//!
//! A plain heading (`fold: None`) is a label in capitals from the icon
//! column on, as INTEGRATIONS' vault heads its sections. A foldable
//! heading (`fold: Some(open)`) is a list row: its chevron in the icon
//! column and its label where the items' names start, as a channel's
//! MEMBERS heads ACTIVE and ARCHIVED, CHANNELS heads a group and every
//! list by day heads a day. Either may take a blank row above or below
//! it, and is filled from border to border while the pointer is on it.
//!
//! The chevron is [`Icon::FoldOpen`] or [`Icon::FoldClosed`]: `▾` and `▸`
//! in a terminal, Carbon's chevron where the front end draws icons itself
//! ([`ListHeading::icons`]), in the same cell.
//!
//! A heading over a whole list it folds away may show how many items the
//! list holds ([`ListHeading::with_count`]): at its right end, one column
//! in from the border, in `muted` on the heading's fill, as a row's time
//! sits. A label too long for the row is cut, never the count.
//!
//! While the heading's name is being edited in place ([`HeadingEdit`]),
//! the typed text is drawn as typed in place of the label, with the cell
//! at the caret lit, and no count.
//!
//! ```text
//!  ▾  ACTIVE                 3
//!
//!  YESTERDAY
//! ```

use super::list_row::{
    cell_style, content_text, icon_lead, list_row, truncate_record_info, CellState, StatusIcon,
    ROW_INSET,
};
use crate::themes::Theme;
use aura_ui::icon::Icon;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[cfg(test)]
mod tests;

/// Where a heading's blank row goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HeadingGap {
    /// No blank row: the heading is one row
    #[default]
    None,
    /// A blank row above the heading, as a group has
    Above,
    /// A blank row below the heading
    Below,
}

/// The heading's name while it is edited in place.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeadingEdit {
    /// What has been typed
    pub text: String,
    /// The caret, a byte offset into `text` on a char boundary
    pub caret: usize,
}

/// A heading over the list items under it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ListHeading {
    /// What it reads; drawn in capitals
    pub label: String,
    /// `Some(open)` draws the fold chevron, `▾` open and `▸` folded
    pub fold: Option<bool>,
    /// Where its blank row goes, if it has one
    pub gap: HeadingGap,
    /// Lit while the pointer is on it
    pub hovered: bool,
    /// Its name being edited in place, drawn instead of the label
    pub edit: Option<HeadingEdit>,
    /// The chevron is the icon's private-use character, for a front end
    /// that draws icons itself ([`Icon::hosted`]), rather than its glyph
    pub icons: bool,
    /// How many items the list under it holds, shown at its right end
    pub count: Option<usize>,
}

impl ListHeading {
    /// A plain heading reading `label`, as the vault heads a section.
    #[must_use]
    pub fn plain(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Self::default()
        }
    }

    /// A foldable heading reading `label`, open or folded.
    #[must_use]
    pub fn foldable(label: impl Into<String>, open: bool) -> Self {
        Self {
            label: label.into(),
            fold: Some(open),
            ..Self::default()
        }
    }

    /// The same heading with its blank row at `gap`.
    #[must_use]
    pub fn with_gap(mut self, gap: HeadingGap) -> Self {
        self.gap = gap;
        self
    }

    /// The same heading, lit or not as under the pointer.
    #[must_use]
    pub fn with_hover(mut self, hovered: bool) -> Self {
        self.hovered = hovered;
        self
    }

    /// The same heading with its chevron drawn by the front end when
    /// `icons` (see [`Self::icons`]).
    #[must_use]
    pub fn with_icons(mut self, icons: bool) -> Self {
        self.icons = icons;
        self
    }

    /// The same heading showing `count` at its right end: how many items
    /// the list it heads holds, folded or not.
    #[must_use]
    pub fn with_count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self
    }

    /// How many rows the heading takes: its own and its blank row.
    #[must_use]
    pub fn height(&self) -> usize {
        if self.gap == HeadingGap::None {
            1
        } else {
            2
        }
    }

    /// The heading's lines `width` columns wide, its blank row included.
    #[must_use]
    pub fn lines(&self, width: usize, theme: &Theme) -> Vec<Line<'static>> {
        let title = self.title(width, theme);
        match self.gap {
            HeadingGap::None => vec![title],
            HeadingGap::Above => vec![Line::default(), title],
            HeadingGap::Below => vec![title, Line::default()],
        }
    }

    /// The heading's own row, without its blank row.
    #[must_use]
    pub fn title(&self, width: usize, theme: &Theme) -> Line<'static> {
        let cell = cell_style(
            theme,
            CellState::of(false, self.hovered),
            content_text(theme),
        );
        let fill = cell
            .bg
            .map_or_else(Style::default, |bg| Style::default().bg(bg));
        let label = self.label.to_uppercase();
        let text = cell.bg.map_or(cell.text, |bg| cell.text.bg(bg));
        let count = self.count.map(|count| count.to_string());
        match (&self.edit, self.fold) {
            (Some(edit), fold) => {
                let fold = fold.map(|open| chevron(open, self.icons, theme));
                edit_row(width, fold, edit, (text, fill), theme)
            }
            (None, Some(open)) => {
                let chevron = chevron(open, self.icons, theme);
                list_row(width, 0, chevron, &label, cell, count.as_deref())
            }
            (None, None) if self.hovered || count.is_some() => {
                let text = if self.hovered {
                    text
                } else {
                    content_text(theme)
                };
                let count = count.map(|count| Span::styled(count, fill.fg(cell.time)));
                plain_row(width, &label, count, (text, fill))
            }
            (None, None) => {
                let room = width.saturating_sub(2 * ROW_INSET);
                let label = truncate_record_info(&label, room);
                Line::from(Span::styled(
                    format!("{:ROW_INSET$}{label}", ""),
                    content_text(theme),
                ))
            }
        }
    }
}

/// The fold chevron in the muted gray, pointing down while `open`, the
/// icon's private-use character when the front end draws `icons`.
fn chevron(open: bool, icons: bool, theme: &Theme) -> StatusIcon {
    let icon = if open {
        Icon::FoldOpen
    } else {
        Icon::FoldClosed
    };
    StatusIcon::new(icon.glyph(icons), theme.colors.muted)
}

/// The heading's row while its name is edited: the chevron `fold` when it
/// folds, then the typed text with the caret's cell lit, the text scrolled
/// so the caret stays in view.
fn edit_row(
    width: usize,
    fold: Option<StatusIcon>,
    edit: &HeadingEdit,
    (text, fill): (Style, Style),
    theme: &Theme,
) -> Line<'static> {
    let mut spans = match fold {
        Some(chevron) => icon_lead(chevron, fill),
        None => vec![Span::styled(format!("{:ROW_INSET$}", ""), fill)],
    };
    let lead: usize = spans.iter().map(Span::width).sum();
    let room = width.saturating_sub(lead + ROW_INSET).max(1);
    let caret = caret_on_boundary(&edit.text, edit.caret);
    let (before, under, after) = split_at_caret(&edit.text, caret, room);
    let caret_style = Style::default()
        .fg(theme.colors.background)
        .bg(theme.colors.foreground);
    spans.push(Span::styled(before, text));
    spans.push(Span::styled(under, caret_style));
    spans.push(Span::styled(after, text));
    padded(spans, width, fill)
}

/// `caret` moved back to the nearest char boundary of `text`.
fn caret_on_boundary(text: &str, caret: usize) -> usize {
    let mut at = caret.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The text before the caret, the cell under it (a blank past the end)
/// and the text after it, cut to `room` columns: the start drops first so
/// the caret stays in view, then the end.
fn split_at_caret(text: &str, caret: usize, room: usize) -> (String, String, String) {
    let (head, tail) = text.split_at(caret);
    let mut chars = tail.chars();
    let under = chars.next().map_or_else(|| " ".to_owned(), String::from);
    let mut before: String = head.to_owned();
    let under_width = UnicodeWidthStr::width(under.as_str()).max(1);
    while UnicodeWidthStr::width(before.as_str()) + under_width > room && !before.is_empty() {
        before.remove(0);
    }
    let mut used = UnicodeWidthStr::width(before.as_str()) + under_width;
    let mut after = String::new();
    for ch in chars {
        let ch_width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + ch_width > room {
            break;
        }
        used += ch_width;
        after.push(ch);
    }
    (before, under, after)
}

/// A plain heading's row filled across with `fill`: the inset, `label`
/// in `text` cut to the room left, then `count`, if any, ending one inset
/// from the right.
fn plain_row(
    width: usize,
    label: &str,
    count: Option<Span<'static>>,
    (text, fill): (Style, Style),
) -> Line<'static> {
    let lead = Span::styled(format!("{:ROW_INSET$}", ""), fill);
    let end = count.as_ref().map_or(0, |count| 1 + count.width());
    let room = width.saturating_sub(2 * ROW_INSET + end);
    let label = Span::styled(truncate_record_info(label, room), text);
    let Some(count) = count else {
        return padded(vec![lead, label], width, fill);
    };
    let used = ROW_INSET + label.width() + count.width() + ROW_INSET;
    let gap = Span::styled(" ".repeat(width.saturating_sub(used)), fill);
    let inset = Span::styled(format!("{:ROW_INSET$}", ""), fill);
    Line::from(vec![lead, label, gap, count, inset])
}

/// `spans` padded with `fill` to `width` columns.
fn padded(mut spans: Vec<Span<'static>>, width: usize, fill: Style) -> Line<'static> {
    let used: usize = spans.iter().map(Span::width).sum();
    spans.push(Span::styled(" ".repeat(width.saturating_sub(used)), fill));
    Line::from(spans)
}
