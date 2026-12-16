//! The input box's text and the ATTACHED strip's thumbnails, handed to
//! a front end that draws them itself while it hosts the chat (phase 9
//! of `docs/desktop-native-chat.md`). The App keeps laying them out in
//! cells, so wrapping, the box's height, the buttons, hover and every
//! attachment rule stay its own. They are handed over in every state of
//! a hosted chat, a conversation on screen or not, and the TERMINAL
//! tab's prompt is too (decision 26).

use super::super::App;
use crate::view::chat::{HostedInput, PendingThumb};
use ratatui::layout::Rect;

/// Text an input method is composing at the input's cursor, not yet
/// typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Composing {
    pub(crate) text: String,
    /// Its own caret, in bytes of `text`, on a character's boundary
    pub(crate) cursor: usize,
}

impl App {
    /// Set the text an input method is composing at the cursor, its own
    /// caret `cursor` bytes in (its end when `None`), or that it composes
    /// nothing. While the chat is hosted the input's rows wrap it with
    /// the typed text, the box grows and scrolls to hold it, and the
    /// caret goes to its caret; each row says which of its bytes it is
    /// ([`crate::view::chat::InputRow::composing`]). Nothing is typed.
    /// A masked prompt (a password, a code) never shows it.
    pub fn set_input_composing(&mut self, composing: Option<(&str, Option<usize>)>) {
        let composing = composing
            .filter(|(text, _)| !text.is_empty())
            .map(|(text, cursor)| Composing {
                text: text.to_string(),
                cursor: boundary_at_or_before(text, cursor.unwrap_or(text.len())),
            });
        if self.host.chat.composing != composing {
            self.host.chat.composing = composing;
            // The box follows the caret, wherever the wheel left it.
            self.input.input_view = None;
            self.ticks.redraw = true;
        }
    }

    /// What an input method is composing, wherever the keys are.
    pub(crate) fn composing(&self) -> Option<&Composing> {
        self.host.chat.composing.as_ref()
    }

    /// What an input method is composing, while the chat is hosted and
    /// none of Notes' own fields has the keys (`app/notes/ime.rs`).
    pub(crate) fn input_composing(&self) -> Option<&Composing> {
        self.host
            .chat
            .composing
            .as_ref()
            .filter(|_| self.host_chat() && self.notes_typing().is_none())
    }
    /// The input's text as last drawn, while the front end hosts the
    /// chat and the input box showed.
    #[must_use]
    pub fn hosted_input(&self) -> Option<&HostedInput> {
        self.host.chat.input.as_ref()
    }

    /// The ATTACHED strip's thumbnails as last drawn, while the front end
    /// hosts the chat.
    #[must_use]
    pub fn pending_thumbs(&self) -> &[PendingThumb] {
        &self.host.chat.thumbs
    }

    /// The cells of [`Self::hosted_input`]'s text and of
    /// [`Self::pending_thumbs`] to draw in: those no menu or modal was
    /// drawn over.
    #[must_use]
    pub fn input_clip(&self) -> &[Rect] {
        &self.host.chat.input_clip
    }

    pub(crate) fn set_hosted_input(&mut self, input: Option<HostedInput>) {
        self.host.chat.input = input;
    }

    pub(crate) fn set_pending_thumbs(&mut self, thumbs: Vec<PendingThumb>) {
        self.host.chat.thumbs = thumbs;
    }

    /// Put the input's cursor before character `chars` of what is typed,
    /// as a click on the text the front end drew asks; a click inside an
    /// attachment token puts it at the token's nearer edge.
    pub fn set_input_cursor(&mut self, chars: usize) {
        let text = &self.input.text;
        let byte = text
            .char_indices()
            .nth(chars)
            .map_or(text.len(), |(at, _)| at);
        let byte = crate::app::line_edit::atoms::nearest_edge(byte, &self.input_token_atoms());
        if self.input.cursor_pos != byte {
            self.input.cursor_pos = byte;
            self.ticks.redraw = true;
        }
    }
}

/// `at`, or the nearest character boundary of `text` before it, at most
/// its end: some input methods put their caret past or inside a
/// character.
fn boundary_at_or_before(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}
