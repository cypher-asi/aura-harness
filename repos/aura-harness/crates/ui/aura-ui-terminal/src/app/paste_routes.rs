//! Every way a paste reaches the prompt, the TERMINAL tab's included.
//!
//! The TERMINAL tab is no pseudo-terminal: its prompt is the app's own
//! input, and Enter runs the whole text as one command. So the routes a
//! terminal emulator offers all end at that input:
//!
//! - Keys ([`is_paste_key`]): Ctrl+V, Ctrl+Shift+V (reported as `v` or
//!   `V`), Cmd+V (Super) and Shift+Insert ask for the clipboard, which the
//!   front end reads before the next frame ([`App::take_paste_request`]).
//!   Ctrl+V pastes at the terminal's prompt too, as in VS Code's terminal
//!   and Windows Terminal: no shell reads the keys, so there is no
//!   literal-next (`^V`) for it to keep.
//! - The text menu: a right click anywhere in the TERMINAL panel offers
//!   Paste into the prompt beside Copy; the CHAT tab's menu only copies.
//! - A middle click, on Linux and the BSDs: anywhere in the TERMINAL
//!   panel or on the input box it asks for the primary selection
//!   ([`App::take_primary_paste_request`]), pasted at the prompt's cursor
//!   as a terminal does, not where the click was. Nothing selected pastes
//!   nothing. macOS and Windows have no primary selection, and there a
//!   middle click does nothing.
//! - A host terminal's own paste arrives as one bracketed paste
//!   (`Event::Paste`), which the crossterm front end always asks for.
//!
//! Bracketed paste: no shell reads the keys, so none can ask for
//! bracketed paste and the app sends no markers. What is pasted always
//! lands whole at the prompt: its lines kept, CRLF and CR made LF, and
//! nothing run until Enter, which is what bracketed paste guarantees. At
//! the terminal's prompt a pasted path to an image is typed as text, and
//! an image on the clipboard is refused with a notice rather than made a
//! chip in a command.

use super::{contains, App, NotificationType, Pane};
use crate::clipboard::Clipboard;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

/// Whether the system has a primary selection a middle click pastes.
const HAS_PRIMARY: bool = cfg!(not(any(target_os = "macos", windows)));

/// Ctrl+V or Cmd+V (Super), with or without Shift, and Shift+Insert: the
/// keys that paste the clipboard.
pub(super) fn is_paste_key(key: KeyEvent) -> bool {
    let chord = key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::SUPER);
    let shift_only = key.modifiers == KeyModifiers::SHIFT;
    match key.code {
        KeyCode::Char('v' | 'V') => chord,
        KeyCode::Insert => shift_only,
        _ => false,
    }
}

impl App {
    /// Ask for the primary selection to be pasted before the next frame.
    fn request_primary_paste(&mut self) {
        self.input.primary_paste_requested = true;
    }

    /// Whether a middle click asked for the primary selection, once. The
    /// front end reads it and hands it to [`Self::paste_primary`].
    pub fn take_primary_paste_request(&mut self) -> bool {
        std::mem::take(&mut self.input.primary_paste_requested)
    }

    /// Paste what the primary selection held, as text at the prompt's
    /// cursor. Nothing selected, or no text, pastes nothing.
    pub fn paste_primary(&mut self, primary: std::io::Result<Clipboard>) {
        self.ticks.redraw = true;
        match primary {
            Ok(Clipboard::Text(text)) => self.handle_paste(&text),
            Ok(Clipboard::Image(_) | Clipboard::Empty) => {}
            Err(e) => self.notifications.show(Some((
                format!("Cannot read the selection: {e}"),
                NotificationType::Error,
            ))),
        }
    }

    /// A middle press in the TERMINAL panel or on the input box asks for
    /// the primary selection. Returns whether it did.
    pub(super) fn middle_click_paste(&mut self, mouse: MouseEvent) -> bool {
        if !HAS_PRIMARY || mouse.kind != MouseEventKind::Down(MouseButton::Middle) {
            return false;
        }
        let (column, row) = (mouse.column, mouse.row);
        let on_input = contains(self.areas.input, column, row);
        let on_terminal = self.terminal_pane() && self.panel_at(column, row) == Some(Pane::Chat);
        if !(on_input || on_terminal) {
            return false;
        }
        self.clear_selection();
        self.request_primary_paste();
        true
    }
}
