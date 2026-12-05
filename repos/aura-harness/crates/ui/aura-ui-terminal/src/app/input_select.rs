//! What of the input box's text is selected, and what can be done with
//! it: select all (Ctrl+A, or the right-click menu's Select all), copy
//! (Ctrl+C), cut (Ctrl+X), and typing, deleting or pasting over it. The
//! keys are `line_select`'s; here are the operations the menu, the
//! clipboard and the desktop share.
//!
//! A masked input (a password, a sign-in code, a secret key) never gives
//! its text to Copy or Cut: it may be selected and typed over, but what
//! it holds stays out of the clipboard.

use super::line_edit::atoms::cover;
use super::line_select::{anchor_of, replace, selected, LineSelection};
use super::{App, AppState};
use std::ops::Range;

impl App {
    /// The selected bytes of the input's text, if any, grown to take in
    /// every attachment token they cut.
    #[must_use]
    pub(crate) fn input_selection(&self) -> Option<Range<usize>> {
        let input = &self.input;
        let range = selected(&input.text, input.cursor_pos, input.selection.as_ref())?;
        Some(cover(range, &self.input_token_atoms()))
    }

    /// Whether all of the input's text is selected.
    pub(crate) fn input_all_selected(&self) -> bool {
        self.input_selection()
            .is_some_and(|range| range.len() == self.input.text.len())
    }

    /// Select all of the input's text, the cursor at its end.
    pub(crate) fn select_all_input(&mut self) {
        let input = &mut self.input;
        input.cursor_pos = input.text.len();
        input.selection = (!input.text.is_empty()).then(|| LineSelection::all(&input.text));
        self.ticks.redraw = true;
    }

    /// Move the cursor a row up or down (to the start or end from the
    /// first or last row), the selection's other end staying: Shift+Up
    /// and Shift+Down.
    pub(crate) fn select_input_row(&mut self, up: bool) {
        let input = &self.input;
        let anchor = anchor_of(&input.text, input.cursor_pos, input.selection.as_ref());
        if !self.move_cursor_line(up) {
            self.input.cursor_pos = if up { 0 } else { self.input.text.len() };
        }
        let input = &mut self.input;
        input.selection = (anchor != input.cursor_pos)
            .then(|| LineSelection::new(anchor, input.cursor_pos, &input.text));
        self.ticks.redraw = true;
    }

    /// Drop the input's selection, as a selection made elsewhere does, so
    /// a copy takes what was selected last.
    pub fn clear_input_selection(&mut self) {
        if self.input.selection.take().is_some() {
            self.ticks.redraw = true;
        }
    }

    /// Delete the selected text, the cursor where it was, and the
    /// attachments of the tokens it held. Returns whether there was any.
    pub(crate) fn delete_input_selection(&mut self) -> bool {
        let Some(range) = self.input_selection() else {
            self.input.selection = None;
            return false;
        };
        let input = &mut self.input;
        input.selection = None;
        replace(&mut input.text, &mut input.cursor_pos, range, "");
        input.reset_slash_menu();
        self.prune_deleted_tokens();
        true
    }

    /// Whether the clipboard holds anything to paste, as far as can be
    /// told.
    pub(crate) fn peek_clipboard(&self) -> crate::clipboard::Peek {
        (self.input.peek.0)()
    }

    /// Answer the text menu's question whether the clipboard holds
    /// anything with `peek`, for tests.
    #[doc(hidden)]
    pub fn set_clipboard_peek(&mut self, peek: fn() -> crate::clipboard::Peek) {
        self.input.peek = super::input_state::PeekClipboard(peek);
    }

    /// Whether the input shows a dot per character: a password, a
    /// sign-in code or a secret integration key.
    pub(crate) fn input_is_masked(&self) -> bool {
        !self.input_is_command()
            && match self.state() {
                AppState::LinkCode | AppState::LoginPassword => true,
                AppState::IntegrationInput => self.integration_input_is_secret(),
                _ => false,
            }
    }

    /// The selected text, unless the input is masked.
    fn input_selected_text(&self) -> Option<String> {
        if self.input_is_masked() {
            return None;
        }
        let range = self.input_selection()?;
        self.input.text.get(range).map(str::to_owned)
    }

    /// Copy the input's selected text after the next frame, as a
    /// selection of the screen is copied. Returns whether there was any
    /// to copy.
    pub fn copy_input_selection(&mut self) -> bool {
        let Some(text) = self.input_selected_text() else {
            return false;
        };
        self.copy_chat_text(text);
        true
    }

    /// Copy the input's selected text, then delete it. Returns whether
    /// there was any.
    pub(crate) fn cut_input_selection(&mut self) -> bool {
        if !self.copy_input_selection() {
            return false;
        }
        self.delete_input_selection();
        self.sync_mentions();
        true
    }
}
