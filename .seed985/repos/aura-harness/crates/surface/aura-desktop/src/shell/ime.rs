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
//!
//! ibus over XIM (X11) sends nothing when Escape cancels a composition,
//! and winit, still composing, then hands every key over as a commit of
//! its text: Enter as `"\r"`. So a commit's control characters act as
//! their keys, and an Escape the window saw (raw, since the input method
//! took it) that the input method doesn't answer within
//! [`CANCEL_GRACE`] ends the composition shown. ibus then draws no
//! composition in the window again, and winit stays stuck composing, so
//! the window starts the input method afresh ([`Shell::take_ime_restart`]).
//! ibus never says a composition ended at all, and winit, which ends it
//! on a commit, drops what ibus draws of the next one; so with ibus the
//! window starts it afresh after each commit too
//! ([`Shell::take_ime_committed`]).

use super::keys::{key_events, typed, Press};
use super::{Effect, Shell};
use crate::chat::input::Preedit;
use crate::geom::{Point, Size};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::{Duration, Instant};
use winit::keyboard::{Key, NamedKey};

/// How long an Escape pressed while composing waits for the input
/// method's answer before the composition shown is dropped. An input
/// method that only steps back (Mozc from its candidates to the reading)
/// answers well within it, so the composition doesn't flicker.
pub const CANCEL_GRACE: Duration = Duration::from_millis(150);

/// The input method's state.
#[derive(Default)]
pub struct Ime {
    /// Text being composed, not yet typed
    pub(super) preedit: Option<Preedit>,
    /// What the last key press typed, since the last commit or composing
    typed: String,
    /// When an Escape was pressed while composing, with no word from the
    /// input method since
    escaped: Option<Instant>,
    /// Whether the input method ended a composition without saying so,
    /// so the window starts it afresh
    restart: bool,
    /// Whether text was committed since the window last asked
    committed: bool,
}

/// The key a control character committed by an input method stands for;
/// `None` for the others, which are dropped.
fn control_key(c: char) -> Option<NamedKey> {
    match c {
        '\r' | '\n' => Some(NamedKey::Enter),
        '\t' => Some(NamedKey::Tab),
        '\u{8}' => Some(NamedKey::Backspace),
        '\u{7f}' => Some(NamedKey::Delete),
        '\u{1b}' => Some(NamedKey::Escape),
        _ => None,
    }
}

impl Shell {
    /// Whether an input method may be used: the input box is drawn
    /// natively, or a field drawn in cells takes typed text (the Notes
    /// editor, its search row or a name field).
    pub fn wants_ime(&self) -> bool {
        if self.phone.shown {
            return self.phone_wants_ime();
        }
        let tui = &self.tabs.front().tui;
        tui.text_caret().is_some() || tui.hosted_input().is_some()
    }

    /// Where the caret was painted, in the window, for the input
    /// method's candidate window: the cell-drawn field's caret when one
    /// has the keys, else the native input's.
    pub fn ime_area(&self) -> Option<(Point, Size)> {
        if self.phone.shown {
            return self.phone_ime_area();
        }
        match self.tabs.front().tui.text_caret() {
            Some(cell) => Some(self.cell_area(cell)),
            None => self.painter.chat().input().caret_area(),
        }
    }

    /// Grid cell `cell` in the window's pixels, under the tab bar. Only
    /// the left column's lists are drawn at a taller pitch, so a cell of
    /// the main column is where its row says.
    fn cell_area(&self, cell: ratatui::layout::Rect) -> (Point, Size) {
        let size = self.metrics.cell;
        let origin = self.metrics.origin(self.grid_area(), self.cols);
        let bar = crate::tab_bar::height(&self.metrics);
        let at = Point::new(
            origin.x + f32::from(cell.x) * size.width,
            bar + origin.y + f32::from(cell.y) * size.height,
        );
        (at, Size::new(size.width, size.height))
    }

    /// The input method is composing `text`, its caret `cursor` bytes in;
    /// empty text ends the composing.
    pub fn ime_preedit(&mut self, text: String, cursor: Option<usize>) {
        let preedit = (!text.is_empty()).then_some(Preedit { text, cursor });
        if preedit.is_some() {
            // What it commits was composed, not typed by the last key.
            self.ime.typed.clear();
            // It answered an Escape. An empty one may be winit's own,
            // just before the commit of a key it took as composed.
            self.ime.escaped = None;
        }
        if preedit != self.ime.preedit {
            self.ime.preedit = preedit;
            self.dirty = true;
        }
    }

    /// The input method committed `text`: type it, unless the last key
    /// already did. Its control characters act as their keys: `"\r"` is
    /// Enter, which sends.
    pub fn ime_commit(&mut self, text: &str, now: Instant) {
        let started = Instant::now();
        self.ime.preedit = None;
        // An Escape it never answered, then this: it cancelled unsaid.
        self.ime.restart |= self.ime.escaped.take().is_some();
        self.ime.committed = true;
        let already = std::mem::take(&mut self.ime.typed);
        self.dirty = true;
        if text.is_empty() || already.ends_with(text) || self.phone_commit(text) {
            return;
        }
        // The cursor shows while typing.
        self.blink_from = now;
        for c in text.chars() {
            if !c.is_control() {
                let tui = &mut self.tabs.front_mut().tui;
                tui.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
                continue;
            }
            let Some(named) = control_key(c) else {
                continue;
            };
            for event in key_events(&Key::Named(named), None, self.modifiers) {
                if self.key_press(event) {
                    self.effects.push(Effect::Exit);
                    return;
                }
            }
        }
        self.settle(started);
    }

    /// Forget any composing: the input method was switched on or off, or
    /// the window or the input box lost the keyboard.
    pub fn ime_reset(&mut self) {
        self.ime.typed.clear();
        self.ime.escaped = None;
        if self.ime.preedit.take().is_some() {
            self.dirty = true;
        }
    }

    /// Escape went down at `now` while the input method takes the keys
    /// (heard raw, on X11): unless the input method answers within
    /// [`CANCEL_GRACE`], the composition shown ends.
    pub fn ime_escape_heard(&mut self, now: Instant) {
        if self.ime.preedit.is_some() {
            self.ime.escaped = Some(now);
        }
    }

    /// When an unanswered Escape ends the composition shown, if one
    /// waits.
    pub(super) fn ime_cancel_due(&self) -> Option<Instant> {
        self.ime.escaped.map(|at| at + CANCEL_GRACE)
    }

    /// End the composition shown when an unanswered Escape is due by
    /// `now`.
    pub(super) fn ime_cancel_if_due(&mut self, now: Instant) {
        if self.ime_cancel_due().is_some_and(|due| due <= now) {
            self.ime.escaped = None;
            // Ended by the input method (fcitx5), nothing to undo.
            if self.ime.preedit.is_some() {
                self.ime_reset();
                self.ime.restart = true;
            }
        }
    }

    /// Whether the input method ended a composition without saying so
    /// since last asked: the window starts it afresh, so it and winit
    /// forget the composition too.
    pub fn take_ime_restart(&mut self) -> bool {
        std::mem::take(&mut self.ime.restart)
    }

    /// Whether the input method committed text since last asked.
    pub fn take_ime_committed(&mut self) -> bool {
        std::mem::take(&mut self.ime.committed)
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
