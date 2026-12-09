//! A text area: many lines of text edited with the keyboard while it has
//! focus, soft-wrapped, scrolled, with undo, find, and decorations its
//! owner gives: styled spans, and hidden ranges the caret steps over as
//! one unit, shown as nothing or as a widget (a task's box). The Notes
//! app's editor draws Markdown's live preview through them.
//!
//! Offsets are bytes of the text, always on char boundaries. Every change
//! is a [`Transaction`]: its edits of the text before it, sorted and
//! apart, and the selection after. A change the user makes is applied
//! and sent to the owner as [`TextAreaMessage::Edited`]; a change the
//! owner makes (another writer, a command) goes in through
//! [`TextAreaState::apply`].
//!
//! The view builds nodes for the rows on screen only, so a long text
//! costs its visible rows to draw. Laying out rows reads the whole text
//! when it wraps (`columns` > 0).

mod buffer;
mod find;
mod history;
mod keys;
mod layout;
mod pointer;
mod style;
mod view;

#[cfg(test)]
mod tests;

pub use layout::VisualRow;
pub use style::{rules, CARET, CLASS, FIND_MATCH, LINE, PLACEHOLDER, SELECTION, WIDGET};

use super::text_input::line::CharWidth;
use crate::behavior::Interaction;
use crate::{Component, Cx, Event, Key, Keyed, Node, ViewCx};
use buffer::Buffer;
use find::Find;
use history::History;
use std::ops::Range;

/// Replace `range` (bytes of the text before) with `insert`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub insert: String,
}

/// One change: its edits, sorted and apart, and the selection after.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transaction {
    pub edits: Vec<Edit>,
    pub anchor: usize,
    pub head: usize,
}

/// Who made a change, which decides its undo step and the selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// Typing: joins the typing step before it when it follows on
    Typing,
    /// A command (a paste, a list continued): one step, its selection
    Command,
    /// Another writer: one step; the selection is kept, moved through
    /// the edits
    Remote,
}

/// What shows instead of a hidden range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Widget {
    /// The owner's id for it, sent back when it is clicked
    pub id: u32,
    pub text: String,
    pub class: &'static str,
}

/// A range the view leaves out, and maybe a widget in its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hidden {
    pub range: Range<usize>,
    pub widget: Option<Widget>,
}

/// A styled range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub class: &'static str,
}

/// What the owner lays over the text.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Decorations {
    /// Sorted and apart
    pub hidden: Vec<Hidden>,
    pub spans: Vec<Span>,
}

/// What a text area shows.
#[derive(Debug, Clone)]
pub struct TextAreaProps {
    pub key: Key,
    /// What it shows while empty
    pub placeholder: String,
    /// Whether it takes no edits (it still moves and selects)
    pub read_only: bool,
    pub decorations: Decorations,
    /// Columns a row wraps at; 0 wraps nothing
    pub columns: usize,
    /// Rows it shows
    pub rows: usize,
    /// The columns a char takes
    pub char_width: CharWidth,
}

impl TextAreaProps {
    /// An area keyed `key`, `columns` by `rows`, a column a char.
    #[must_use]
    pub fn new(key: impl Into<Key>, columns: usize, rows: usize) -> Self {
        Self {
            key: key.into(),
            placeholder: String::new(),
            read_only: false,
            decorations: Decorations::default(),
            columns,
            rows,
            char_width: |_| 1,
        }
    }
}

impl Keyed for TextAreaProps {
    fn key(&self) -> &Key {
        &self.key
    }
}

/// What a text area remembers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextAreaState {
    buffer: Buffer,
    caret: usize,
    anchor: Option<usize>,
    history: History,
    /// The first visual row shown
    pub scroll: usize,
    /// The column Up and Down keep to
    preferred: Option<usize>,
    pub interaction: Interaction,
    find: Find,
    dragging: bool,
}

/// What a text area tells its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextAreaMessage {
    /// The user changed the text by this (already applied)
    Edited(Transaction),
    /// The widget with this id was clicked
    WidgetClicked(u32),
    /// The caret or selection moved
    Moved,
}

impl TextAreaState {
    /// `text`, the caret at its start.
    #[must_use]
    pub fn with_text(text: impl Into<String>) -> Self {
        Self {
            buffer: Buffer::new(text.into()),
            ..Self::default()
        }
    }

    #[must_use]
    pub fn text(&self) -> &str {
        self.buffer.text()
    }

    /// Replace the whole text: history forgotten, the caret at the start.
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.buffer = Buffer::new(text.into());
        self.history.clear();
        self.caret = 0;
        self.anchor = None;
        self.scroll = 0;
        self.find = Find::default();
    }

    /// The selected bytes; empty at the caret when nothing is.
    #[must_use]
    pub fn selection(&self) -> Range<usize> {
        let anchor = self.anchor.unwrap_or(self.caret);
        anchor.min(self.caret)..anchor.max(self.caret)
    }

    #[must_use]
    pub const fn caret(&self) -> usize {
        self.caret
    }

    /// Select `anchor..head`, the caret at `head`, both on boundaries.
    pub fn set_selection(&mut self, anchor: usize, head: usize) {
        let text = self.buffer.text();
        let anchor = super::text_input::line::floor_boundary(text, anchor);
        self.caret = super::text_input::line::floor_boundary(text, head);
        self.anchor = (anchor != self.caret).then_some(anchor);
        self.preferred = None;
    }

    /// Apply `tx` made by `origin`; `false`, and nothing changed, when
    /// its edits are out of bounds, off char boundaries or overlapping.
    pub fn apply(&mut self, tx: &Transaction, origin: Origin) -> bool {
        if !self.buffer.valid(&tx.edits) {
            return false;
        }
        let before = (self.anchor.unwrap_or(self.caret), self.caret);
        let backward = self.buffer.apply(&tx.edits);
        if origin == Origin::Remote {
            let (anchor, head) = (map(before.0, &tx.edits), map(before.1, &tx.edits));
            self.set_selection(anchor, head);
        } else {
            self.set_selection(tx.anchor, tx.head);
        }
        let after = (self.anchor.unwrap_or(self.caret), self.caret);
        self.history
            .record((tx.edits.clone(), backward), (before, after), origin);
        if !self.find.query.is_empty() {
            let query = self.find.query.clone();
            self.find = Find::search(self.buffer.text(), &query);
        }
        true
    }

    /// Undo the last step; the transaction that did it.
    pub fn undo(&mut self) -> Option<Transaction> {
        let tx = self.history.undo()?;
        self.replay(&tx);
        Some(tx)
    }

    /// Redo the last undone step; the transaction that did it.
    pub fn redo(&mut self) -> Option<Transaction> {
        let tx = self.history.redo()?;
        self.replay(&tx);
        Some(tx)
    }

    fn replay(&mut self, tx: &Transaction) {
        if self.buffer.valid(&tx.edits) {
            self.buffer.apply(&tx.edits);
        }
        self.set_selection(tx.anchor, tx.head);
    }

    /// Every visual row.
    #[must_use]
    pub fn rows(&self, props: &TextAreaProps) -> Vec<VisualRow> {
        layout::rows(&self.buffer, props)
    }

    /// The byte at visual row `row` (from the top of the text) and
    /// `column`, never inside a hidden range.
    #[must_use]
    pub fn offset_at(&self, props: &TextAreaProps, row: usize, column: usize) -> usize {
        let rows = self.rows(props);
        rows.get(row.min(rows.len().saturating_sub(1)))
            .map_or(0, |r| layout::offset_in(&self.buffer, props, r, column))
    }

    /// The caret's visual row and column.
    #[must_use]
    pub fn caret_cell(&self, props: &TextAreaProps) -> Option<(usize, usize)> {
        let rows = self.rows(props);
        let index = layout::row_of(&rows, self.caret);
        let row = rows.get(index)?;
        Some((
            index,
            layout::column_of(&self.buffer, props, row, self.caret),
        ))
    }

    /// Scroll so the caret's row shows.
    pub fn scroll_to_caret(&mut self, props: &TextAreaProps) {
        let Some((row, _)) = self.caret_cell(props) else {
            return;
        };
        let shown = props.rows.max(1);
        if row < self.scroll {
            self.scroll = row;
        } else if row >= self.scroll + shown {
            self.scroll = row + 1 - shown;
        }
    }

    /// Find `query`, ignoring case; how many matches.
    pub fn find(&mut self, query: &str) -> usize {
        self.find = Find::search(self.buffer.text(), query);
        self.find.matches.len()
    }

    /// Select the next (or previous) match; whether there was one.
    pub fn find_next(&mut self, forward: bool) -> bool {
        let from = if forward {
            self.selection().end
        } else {
            self.selection().start
        };
        let Some(found) = self.find.step(from, forward) else {
            return false;
        };
        self.set_selection(found.start, found.end);
        true
    }

    pub fn clear_find(&mut self) {
        self.find = Find::default();
    }
}

/// Where byte `at` lands after `edits`: past a replaced range's insert
/// when it was inside it.
fn map(at: usize, edits: &[Edit]) -> usize {
    let mut shift: isize = 0;
    for edit in edits {
        if edit.range.start > at {
            break;
        }
        let added = edit.insert.len().cast_signed();
        if at < edit.range.end {
            return (edit.range.start.cast_signed() + shift + added).cast_unsigned();
        }
        shift += added - edit.range.len().cast_signed();
    }
    (at.cast_signed() + shift).cast_unsigned()
}

/// The text area component.
pub struct TextArea;

impl Component for TextArea {
    type Props = TextAreaProps;
    type State = TextAreaState;
    type Message = TextAreaMessage;

    /// Tracks hover and focus; places the caret and drags a selection
    /// with the pointer, scrolls with the wheel, and while focused edits
    /// on [`Event::Text`] and keys.
    fn update(
        props: &TextAreaProps,
        state: &mut TextAreaState,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<TextAreaMessage> {
        state.interaction.handle(event, cx.bounds);
        state.caret = state.caret.min(state.buffer.len());
        if let Some(message) = pointer::handle(props, state, event, cx.bounds) {
            return message;
        }
        if !state.interaction.is_focused() {
            return None;
        }
        let message = match event {
            Event::Text(typed) if !props.read_only => keys::insert(state, typed, Origin::Typing),
            Event::Key(key) => keys::on_key(props, state, *key),
            _ => None,
        };
        if message.is_some() {
            state.scroll_to_caret(props);
        }
        message
    }

    fn view(props: &TextAreaProps, state: &TextAreaState, cx: &ViewCx<'_>) -> Node {
        view::view(props, state, cx)
    }
}
