//! A text input: one line of text edited with the keyboard while it has
//! focus. Typing inserts at the caret, replacing any selection;
//! Backspace and Delete remove; Left and Right move the caret, Home and
//! End go to the ends, with Shift extending the selection; Ctrl+A
//! selects everything; Enter submits and Escape cancels. The caret and
//! selection count chars, so no edit splits one. Its look comes from the
//! `text-input` rules. A backend that draws the line in columns scrolls
//! it and takes the pointer through [`line`].

pub mod line;
mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::{rules, CARET, CLASS, PLACEHOLDER, SELECTION};

use crate::behavior::Interaction;
use crate::event::{Key as KeyPress, KeyCode};
use crate::{Component, Cx, Event, Key, Keyed, Node, ViewCx};

/// What a text input shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextInputProps {
    /// Its key, where it is clicked and laid out
    pub key: Key,
    /// What it shows while empty, such as `Search`
    pub placeholder: String,
    /// Whether it takes no input
    pub disabled: bool,
}

impl TextInputProps {
    /// A text input keyed `key` showing `placeholder` while empty.
    #[must_use]
    pub fn new(key: impl Into<Key>, placeholder: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            placeholder: placeholder.into(),
            disabled: false,
        }
    }
}

impl Keyed for TextInputProps {
    fn key(&self) -> &Key {
        &self.key
    }
}

/// What a text input remembers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TextInputState {
    /// The text
    pub text: String,
    /// Where the caret is, in chars from the start
    pub caret: usize,
    /// The other end of the selection, in chars; `None` or the caret's
    /// place when nothing is selected
    pub anchor: Option<usize>,
    /// Its hover, press and focus
    pub interaction: Interaction,
}

/// What a text input tells its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextInputMessage {
    /// An edit changed the text to this
    Changed(String),
    /// Enter was pressed on this text
    Submitted(String),
    /// Escape was pressed
    Cancelled,
}

impl TextInputState {
    /// `text`, with the caret at its end.
    #[must_use]
    pub fn with_text(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            caret: text.chars().count(),
            text,
            ..Self::default()
        }
    }

    /// How many chars the text holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.text.chars().count()
    }

    /// Whether the text is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// The selection's start and end, in chars; `None` when nothing is
    /// selected.
    #[must_use]
    pub fn selection(&self) -> Option<(usize, usize)> {
        let len = self.len();
        let caret = self.caret.min(len);
        let anchor = self.anchor?.min(len);
        (anchor != caret).then(|| (anchor.min(caret), anchor.max(caret)))
    }

    /// The text before the selection, the selection and the text after
    /// it; with nothing selected, the text before and after the caret.
    #[must_use]
    pub fn pieces(&self) -> (&str, &str, &str) {
        let caret = self.caret.min(self.len());
        let (start, end) = self.selection().unwrap_or((caret, caret));
        let (start, end) = (self.byte(start), self.byte(end));
        (
            self.text.get(..start).unwrap_or_default(),
            self.text.get(start..end).unwrap_or_default(),
            self.text.get(end..).unwrap_or_default(),
        )
    }

    /// Select the whole text, the caret at its end.
    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.caret = self.len();
    }

    /// The byte offset of char `at`; the text's length past its end.
    fn byte(&self, at: usize) -> usize {
        self.text
            .char_indices()
            .nth(at)
            .map_or(self.text.len(), |(byte, _)| byte)
    }

    /// Replace chars `from..to` with `with`, the caret after it and
    /// nothing selected.
    fn splice(&mut self, from: usize, to: usize, with: &str) {
        let (start, end) = (self.byte(from), self.byte(to.max(from)));
        let before = self.text.get(..start).unwrap_or_default();
        let after = self.text.get(end..).unwrap_or_default();
        self.text = format!("{before}{with}{after}");
        self.caret = from + with.chars().count();
        self.anchor = None;
    }

    /// Insert `typed` at the caret over the selection, without control
    /// characters (one line); whether the text changed.
    fn insert(&mut self, typed: &str) -> bool {
        let typed: String = typed.chars().filter(|c| !c.is_control()).collect();
        if typed.is_empty() {
            return false;
        }
        let (from, to) = self.selection().unwrap_or((self.caret, self.caret));
        self.splice(from, to, &typed);
        true
    }

    /// Remove the selection, or the char before the caret (`back`) or
    /// after it; whether the text changed.
    fn remove(&mut self, back: bool) -> bool {
        if let Some((from, to)) = self.selection() {
            self.splice(from, to, "");
            return true;
        }
        let caret = self.caret;
        match (back, caret.checked_sub(1)) {
            (true, Some(before)) => self.splice(before, caret, ""),
            (false, _) if caret < self.len() => self.splice(caret, caret + 1, ""),
            _ => return false,
        }
        true
    }

    /// Put the caret at char `to`, extending the selection from where
    /// the caret was when `extend`, else selecting nothing.
    fn move_to(&mut self, to: usize, extend: bool) {
        if extend {
            self.anchor.get_or_insert(self.caret);
        } else {
            self.anchor = None;
        }
        self.caret = to.min(self.len());
    }

    /// Move the caret a char on (`forward`) or back; without `extend`, a
    /// selection collapses to its end that way instead.
    fn step(&mut self, forward: bool, extend: bool) {
        let to = match self.selection() {
            Some((start, end)) if !extend => {
                if forward {
                    end
                } else {
                    start
                }
            }
            _ if forward => self.caret.saturating_add(1),
            _ => self.caret.saturating_sub(1),
        };
        self.move_to(to, extend);
    }
}

/// The text input component.
pub struct TextInput;

impl Component for TextInput {
    type Props = TextInputProps;
    type State = TextInputState;
    type Message = TextInputMessage;

    /// Tracks hover and focus ([`Event::Focus`]) at `cx.bounds`; while
    /// focused and enabled, edits on [`Event::Text`] and keys.
    fn update(
        props: &TextInputProps,
        state: &mut TextInputState,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<TextInputMessage> {
        state.interaction.set_disabled(props.disabled);
        state.interaction.handle(event, cx.bounds);
        state.caret = state.caret.min(state.len());
        if props.disabled || !state.interaction.is_focused() {
            return None;
        }
        let changed = match event {
            Event::Text(typed) => state.insert(typed),
            Event::Key(key) => return on_key(state, *key),
            _ => false,
        };
        changed.then(|| TextInputMessage::Changed(state.text.clone()))
    }

    fn view(props: &TextInputProps, state: &TextInputState, cx: &ViewCx<'_>) -> Node {
        view::view(props, state, cx)
    }
}

/// Handle `key` pressed while focused.
fn on_key(state: &mut TextInputState, key: KeyPress) -> Option<TextInputMessage> {
    let shift = key.modifiers.shift;
    let changed = match key.code {
        KeyCode::Enter => return Some(TextInputMessage::Submitted(state.text.clone())),
        KeyCode::Escape => return Some(TextInputMessage::Cancelled),
        KeyCode::Char(c) if key.modifiers.ctrl && c.eq_ignore_ascii_case(&'a') => {
            state.select_all();
            false
        }
        KeyCode::Backspace => state.remove(true),
        KeyCode::Delete => state.remove(false),
        KeyCode::Left | KeyCode::Right => {
            state.step(key.code == KeyCode::Right, shift);
            false
        }
        KeyCode::Home => {
            state.move_to(0, shift);
            false
        }
        KeyCode::End => {
            state.move_to(state.len(), shift);
            false
        }
        _ => false,
    };
    changed.then(|| TextInputMessage::Changed(state.text.clone()))
}
