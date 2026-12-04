//! The heading over a run of list items: one component for every list
//! heading and collapsible header, so they all look and behave the same.
//!
//! Every heading is one row (`design::HEADING_ROWS`) filled from border to
//! border. Its label is in capitals, at the items' size on the content
//! face, in the secondary gray (`design::heading_text`), and starts where
//! the items' names start (`design::NAME_COLUMN`), so headings and rows
//! line up. A foldable heading (`fold: Some(open)`) draws its chevron in
//! the items' icon column; a plain heading (`fold: None`) leaves that
//! column blank. A channel's MEMBERS heads ACTIVE and ARCHIVED with it,
//! INFO its sections, CHANNELS a group, every list by day a day, and the
//! vault its sections. A heading may still take a blank row above or
//! below it ([`HeadingGap`]), but no list does: nothing leaves a gap after
//! a section's content. An item row that folds what hangs under it draws
//! the same chevron ([`fold_chevron`]) in its icon column.
//!
//! The chevron is [`Icon::FoldOpen`] or [`Icon::FoldClosed`]: `▾` and `▸`
//! in a terminal, Carbon's chevron where the front end draws icons itself
//! ([`ListHeading::icons`]), in the same cell.
//!
//! A heading may show how many items the list under it holds
//! ([`ListHeading::with_count`]) and end in a copy button
//! ([`ListHeading::with_button`]): the button at its right end, one
//! column in from the border, the count left of it in `muted`, as a row's
//! time sits. A label too long for the row is cut, never the count or the
//! button. Where the button went is [`ListHeading::button_columns`], for
//! whoever handles its click.
//!
//! A drawer's heading says more and does more: words after the label in
//! their own styles ([`ListHeading::with_detail`], such as its counts),
//! cut before the label is, and [`Button`]s at the right end between the
//! count and the copy button ([`ListHeading::with_actions`]), placed by
//! [`ListHeading::action_columns`]. Buttons side by side, the actions and
//! the copy button after them, leave [`design::BUTTON_GAP`] between them,
//! so their hover fills never touch.
//!
//! While the heading's name is being edited in place ([`HeadingEdit`]),
//! the typed text is drawn as typed in place of the label, with the cell
//! at the caret lit, what is selected in the selection's colors, and no
//! count or button.
//!
//! ```text
//!  ▾  ACTIVE                 3
//!  ●  rust-engineer       REN4
//!     YESTERDAY
//!  ▾  CHANNEL                ⧉
//! ```

use super::button::Button;
use super::copy_button::CopyButton;
use super::list_row::{fill_style, icon_lead, truncate_record_info, CellState, StatusIcon};
use super::text_selection::selected_spans;
use crate::design::{self, BUTTON_GAP, NAME_COLUMN, ROW_INSET};
use crate::themes::Theme;
use aura_ui::icon::Icon;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::ops::Range;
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
    /// The selected bytes of `text`, drawn in the selection's colors
    pub selection: Option<std::ops::Range<usize>>,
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
    /// A copy button at its right end
    pub button: Option<CopyButton>,
    /// Words after the label, in their own styles; cut before the label
    pub detail: Vec<Span<'static>>,
    /// Buttons at its right end, left to right, after the count and
    /// before the copy button
    pub actions: Vec<Button>,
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

    /// The same heading ending in `button`.
    #[must_use]
    pub const fn with_button(mut self, button: CopyButton) -> Self {
        self.button = Some(button);
        self
    }

    /// The same heading with `detail` after its label.
    #[must_use]
    pub fn with_detail(mut self, detail: Vec<Span<'static>>) -> Self {
        self.detail = detail;
        self
    }

    /// The same heading with `actions` at its right end.
    #[must_use]
    pub fn with_actions(mut self, actions: Vec<Button>) -> Self {
        self.actions = actions;
        self
    }

    /// The columns of a row `width` wide its button is drawn in, when it
    /// has one and there is room for it beside the label's column.
    #[must_use]
    pub fn button_columns(&self, width: usize) -> Option<Range<usize>> {
        let button = self.button.filter(|_| self.edit.is_none())?;
        let end = width.checked_sub(ROW_INSET)?;
        let start = end.checked_sub(button.width())?;
        (start > NAME_COLUMN).then_some(start..end)
    }

    /// The columns of a row `width` wide each of its actions is drawn
    /// in, left to right, [`design::BUTTON_GAP`] apart and that far from
    /// the copy button: all of them when they fit beside the label's
    /// column, else none.
    #[must_use]
    pub fn action_columns(&self, width: usize) -> Vec<Range<usize>> {
        if self.edit.is_some() || self.actions.is_empty() {
            return Vec::new();
        }
        let Some(mut end) = width.checked_sub(ROW_INSET) else {
            return Vec::new();
        };
        if let Some(button) = self.button_columns(width) {
            end = button.start.saturating_sub(BUTTON_GAP);
        }
        let mut columns = Vec::with_capacity(self.actions.len());
        for action in self.actions.iter().rev() {
            if !columns.is_empty() {
                end = end.saturating_sub(BUTTON_GAP);
            }
            let Some(start) = end.checked_sub(action.width()) else {
                return Vec::new();
            };
            columns.push(start..end);
            end = start;
        }
        if end <= NAME_COLUMN {
            return Vec::new();
        }
        columns.reverse();
        columns
    }

    /// Columns its actions take side by side, the gaps between them
    /// included.
    #[must_use]
    pub fn actions_width(&self) -> usize {
        let buttons: usize = self.actions.iter().map(Button::width).sum();
        buttons + BUTTON_GAP * self.actions.len().saturating_sub(1)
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
        let cell = fill_style(
            theme,
            CellState::of(false, self.hovered),
            design::heading_text(theme),
        );
        let fill = cell
            .bg
            .map_or_else(Style::default, |bg| Style::default().bg(bg));
        let text = fill.patch(cell.text);
        let lead = match self.fold {
            Some(open) => icon_lead(fold_chevron(open, self.icons, theme), fill),
            None => vec![Span::styled(" ".repeat(NAME_COLUMN), fill)],
        };
        if let Some(edit) = &self.edit {
            return edit_row(width, lead, edit, (text, fill), theme);
        }
        let mut end = Vec::new();
        if let Some(count) = self.count {
            end.push(Span::styled(count.to_string(), fill.fg(cell.time)));
        }
        let actions = self.action_columns(width);
        let gap = || Span::styled(" ".repeat(BUTTON_GAP), fill);
        if !actions.is_empty() {
            if !end.is_empty() {
                end.push(Span::styled(" ", fill));
            }
            for (at, action) in self.actions.iter().enumerate() {
                if at > 0 {
                    end.push(gap());
                }
                end.push(action.span(theme, self.icons, fill));
            }
        }
        if let Some(button) = self.button.filter(|_| self.button_columns(width).is_some()) {
            if !actions.is_empty() {
                end.push(gap());
            } else if !end.is_empty() {
                end.push(Span::styled(" ", fill));
            }
            end.push(button.span(theme, self.icons, fill));
        }
        let label = (self.label.to_uppercase(), self.detail.clone());
        label_row(width, (lead, label, end), (text, fill))
    }
}

/// A heading's row filled across with `fill`: `lead`, the label in `text`
/// cut to the room left, then `end` (its count and button), if any,
/// ending one inset from the right.
fn label_row(
    width: usize,
    (lead, (label, detail), end): (Vec<Span<'static>>, Label, Vec<Span<'static>>),
    (text, fill): (Style, Style),
) -> Line<'static> {
    let used = |spans: &[Span<'static>]| spans.iter().map(Span::width).sum::<usize>();
    let (lead_width, end_width) = (used(&lead), used(&end));
    // A label with nothing after it may run to the border, as a row's
    // name does; one with a count or a button keeps a blank before them
    // and the inset after them.
    let end_room = if end.is_empty() {
        0
    } else {
        1 + end_width + ROW_INSET
    };
    let room = width.saturating_sub(lead_width + end_room);
    let mut spans = lead;
    spans.extend(label_spans(&label, detail, room, (text, fill)));
    if end.is_empty() {
        return padded(spans, width, fill);
    }
    let gap = width.saturating_sub(used(&spans) + end_width + ROW_INSET);
    spans.push(Span::styled(" ".repeat(gap), fill));
    spans.extend(end);
    padded(spans, width, fill)
}

/// A heading's label in capitals and the detail after it.
type Label = (String, Vec<Span<'static>>);

/// Blanks between a label and its detail.
const DETAIL_GAP: usize = 2;

/// `label` in `text`, then `detail` after a gap, in `room` columns: the
/// detail is cut first, then the label.
fn label_spans(
    label: &str,
    detail: Vec<Span<'static>>,
    room: usize,
    (text, fill): (Style, Style),
) -> Vec<Span<'static>> {
    let label = truncate_record_info(label, room);
    let mut left = room.saturating_sub(UnicodeWidthStr::width(label.as_str()));
    let mut spans = vec![Span::styled(label, text)];
    if detail.is_empty() || left <= DETAIL_GAP {
        return spans;
    }
    spans.push(Span::styled(" ".repeat(DETAIL_GAP), fill));
    left -= DETAIL_GAP;
    for span in detail {
        if left == 0 {
            break;
        }
        let content = cut(&span.content, left);
        left = left.saturating_sub(UnicodeWidthStr::width(content.as_str()));
        spans.push(Span::styled(content, fill.patch(span.style)));
    }
    spans
}

/// `text` in at most `room` columns, ending in `…` where it was cut.
fn cut(text: &str, room: usize) -> String {
    if UnicodeWidthStr::width(text) <= room {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let ch_width = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + ch_width + 1 > room {
            break;
        }
        used += ch_width;
        out.push(ch);
    }
    out.push('…');
    out
}

/// The fold chevron in the icon gray (`design::icon_color`), pointing
/// down while `open`, the icon's private-use character when the front end
/// draws `icons`. A heading draws it in its icon column; an item row that
/// folds what hangs under it (a member with subagents, a plan, a folder)
/// puts it in its own icon column, so every fold looks the same.
#[must_use]
pub fn fold_chevron(open: bool, icons: bool, theme: &Theme) -> StatusIcon {
    let icon = if open {
        Icon::FoldOpen
    } else {
        Icon::FoldClosed
    };
    StatusIcon::new(icon.glyph(icons), design::icon_color(theme))
}

/// Whether `icon` is the chevron [`fold_chevron`] draws, either face, and
/// then whether it points down: the row it leads is open. `None` for any
/// other icon.
#[must_use]
pub fn fold_state(icon: &StatusIcon) -> Option<bool> {
    let glyph = icon.glyph();
    let is = |fold: Icon| glyph == fold.glyph(true) || glyph == fold.glyph(false);
    if is(Icon::FoldOpen) {
        Some(true)
    } else if is(Icon::FoldClosed) {
        Some(false)
    } else {
        None
    }
}

/// The heading's row while its name is edited: `lead` (the chevron when
/// it folds, else the blank icon column), then the typed text with the
/// caret's cell lit, the text scrolled so the caret stays in view.
fn edit_row(
    width: usize,
    lead: Vec<Span<'static>>,
    edit: &HeadingEdit,
    (text, fill): (Style, Style),
    theme: &Theme,
) -> Line<'static> {
    let mut spans = lead;
    let lead: usize = spans.iter().map(Span::width).sum();
    let room = width.saturating_sub(lead + ROW_INSET).max(1);
    let caret = caret_on_boundary(&edit.text, edit.caret);
    let (before, under, after) = split_at_caret(&edit.text, caret, room);
    let caret_style = Style::default()
        .fg(theme.colors.background)
        .bg(theme.colors.foreground);
    let selection = edit.selection.as_ref();
    let at = caret - before.len();
    spans.extend(selected_spans(&before, at, selection, text, theme));
    let after_at = caret + under.len().min(edit.text.len() - caret);
    spans.push(Span::styled(under, caret_style));
    spans.extend(selected_spans(&after, after_at, selection, text, theme));
    padded(spans, width, fill)
}

/// `caret` moved back to the nearest char boundary of `text`.
pub(super) fn caret_on_boundary(text: &str, caret: usize) -> usize {
    let mut at = caret.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The text before the caret, the cell under it (a blank past the end)
/// and the text after it, cut to `room` columns: the start drops first so
/// the caret stays in view, then the end.
pub(super) fn split_at_caret(text: &str, caret: usize, room: usize) -> (String, String, String) {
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

/// `spans` padded with `fill` to `width` columns.
fn padded(mut spans: Vec<Span<'static>>, width: usize, fill: Style) -> Line<'static> {
    let used: usize = spans.iter().map(Span::width).sum();
    spans.push(Span::styled(" ".repeat(width.saturating_sub(used)), fill));
    Line::from(spans)
}
