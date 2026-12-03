//! Typing through an input method (phase 9 of
//! `docs/desktop-native-chat.md`): the text it is composing shows at the
//! input's caret and reaches the App only once committed, and committed
//! text is typed once.
//!
//! The window allows an input method only while the input box is drawn
//! natively, and puts its candidate window under the caret. While text
//! is being composed, keys are the input method's: the window does not
//! type them too. Some systems send a key's text both as a key press and
//! as a commit; a commit of exactly what the last key typed, with no
//! composing between, is not typed again.
//!
//! A composition that never hears its end would take every key, so it
//! ends when the input method is switched on or off, when the window
//! loses the keyboard, and when the input box is no longer drawn
//! natively (decision 24).

use super::keys::{typed, Press};
use super::Shell;
use crate::chat::input::Preedit;
use crate::geom::{Point, Size};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::Instant;

/// The input method's state.
#[derive(Default)]
pub struct Ime {
    /// Text being composed, not yet typed
    pub(super) preedit: Option<Preedit>,
    /// What the last key press typed, since the last commit or composing
    typed: String,
}

impl Shell {
    /// Whether an input method may be used: the input box is drawn
    /// natively.
    pub fn wants_ime(&self) -> bool {
        self.tabs.front().tui.hosted_input().is_some()
    }

    /// Where the caret was painted, in the window, for the input
    /// method's candidate window.
    pub fn ime_area(&self) -> Option<(Point, Size)> {
        self.painter.chat().input().caret_area()
    }

    /// The input method is composing `text`, its caret `cursor` bytes in;
    /// empty text ends the composing.
    pub fn ime_preedit(&mut self, text: String, cursor: Option<usize>) {
        let preedit = (!text.is_empty()).then_some(Preedit { text, cursor });
        if preedit.is_some() {
            // What it commits was composed, not typed by the last key.
            self.ime.typed.clear();
        }
        if preedit != self.ime.preedit {
            self.ime.preedit = preedit;
            self.dirty = true;
        }
    }

    /// The input method committed `text`: type it, unless the last key
    /// already did.
    pub fn ime_commit(&mut self, text: &str, now: Instant) {
        let started = Instant::now();
        self.ime.preedit = None;
        let already = std::mem::take(&mut self.ime.typed);
        self.dirty = true;
        if text.is_empty() || already.ends_with(text) {
            return;
        }
        // The cursor shows while typing.
        self.blink_from = now;
        let tui = &mut self.tabs.front_mut().tui;
        for c in text.chars() {
            tui.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        self.settle(started);
    }

    /// Forget any composing: the input method was switched on or off, or
    /// the window or the input box lost the keyboard.
    pub fn ime_reset(&mut self) {
        self.ime.typed.clear();
        if self.ime.preedit.take().is_some() {
            self.dirty = true;
        }
    }

    /// Whether `press` is the input method's, so the window leaves it:
    /// any key while text is being composed in the input box. Otherwise
    /// notes what it types.
    pub(super) fn ime_takes(&mut self, press: &Press) -> bool {
        if self.ime.preedit.is_some() {
            if self.wants_ime() {
                return true;
            }
            // The input box went while composing: its end never comes.
            self.ime_reset();
        }
        // The last key's text only: a duplicate commit follows its key.
        self.ime.typed.clear();
        self.ime
            .typed
            .push_str(typed(press.text.as_deref()).unwrap_or_default());
        false
    }

    /// A key pressed in the window: the input method's while it composes
    /// (see [`Self::ime_takes`]), else the window's and the UI's.
    pub fn key_from_window(&mut self, press: &Press, now: Instant) {
        if !self.ime_takes(press) {
            self.key_pressed(press, now);
        }
    }
}
