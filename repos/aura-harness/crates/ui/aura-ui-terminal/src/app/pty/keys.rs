//! Keys for the shell, encoded as xterm sends them, and the keys the
//! TERMINAL tab keeps for itself.

use crate::app::{App, ChatTab};
use aura_exec_pty::Modes;
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use std::time::Duration;

/// Longest a key waits for its echo before the frame that shows it, so
/// both show in the same frame.
const ECHO_WAIT: Duration = Duration::from_millis(4);

/// The bytes xterm sends for `key`, given the program's `modes`: `None`
/// for a release, a key with Super (the app's: Cmd+C, Cmd+V) or a key
/// that sends nothing.
#[must_use]
pub fn encode_key(key: KeyEvent, modes: Modes) -> Option<Vec<u8>> {
    if key.kind == KeyEventKind::Release || key.modifiers.contains(KeyModifiers::SUPER) {
        return None;
    }
    let mods = key.modifiers;
    let alt = mods.contains(KeyModifiers::ALT);
    let bytes = match key.code {
        KeyCode::Char(c) => char_bytes(c, mods),
        KeyCode::Enter => b"\r".to_vec(),
        KeyCode::Tab if mods.contains(KeyModifiers::SHIFT) => return Some(b"\x1b[Z".to_vec()),
        KeyCode::Tab => b"\t".to_vec(),
        KeyCode::BackTab => return Some(b"\x1b[Z".to_vec()),
        KeyCode::Backspace if mods.contains(KeyModifiers::CONTROL) => vec![0x08],
        KeyCode::Backspace => vec![0x7f],
        KeyCode::Esc => vec![0x1b],
        code => return special_key(code, modifier_param(mods), modes),
    };
    Some(if alt {
        [&[0x1b][..], &bytes].concat()
    } else {
        bytes
    })
}

/// A character typed: as it is, or its control code with Ctrl.
fn char_bytes(c: char, mods: KeyModifiers) -> Vec<u8> {
    if !mods.contains(KeyModifiers::CONTROL) {
        return c.to_string().into_bytes();
    }
    let code = match c {
        'a'..='z' => c as u8 - b'a' + 1,
        'A'..='Z' => c as u8 - b'A' + 1,
        '@' | ' ' | '2' => 0,
        '[' | '3' => 0x1b,
        '\\' | '4' => 0x1c,
        ']' | '5' => 0x1d,
        '^' | '6' | '~' => 0x1e,
        '_' | '-' | '/' | '7' => 0x1f,
        '?' | '8' => 0x7f,
        _ => return c.to_string().into_bytes(),
    };
    vec![code]
}

/// xterm's modifier parameter: 1 + Shift 1 + Alt 2 + Ctrl 4; `None`
/// without any.
fn modifier_param(mods: KeyModifiers) -> Option<u8> {
    let mut param = 1;
    if mods.contains(KeyModifiers::SHIFT) {
        param += 1;
    }
    if mods.contains(KeyModifiers::ALT) {
        param += 2;
    }
    if mods.contains(KeyModifiers::CONTROL) {
        param += 4;
    }
    (param > 1).then_some(param)
}

/// Cursor, editing and function keys.
fn special_key(code: KeyCode, param: Option<u8>, modes: Modes) -> Option<Vec<u8>> {
    let text = match code {
        KeyCode::Up => letter_key('A', param, modes.app_cursor),
        KeyCode::Down => letter_key('B', param, modes.app_cursor),
        KeyCode::Right => letter_key('C', param, modes.app_cursor),
        KeyCode::Left => letter_key('D', param, modes.app_cursor),
        KeyCode::Home => letter_key('H', param, modes.app_cursor),
        KeyCode::End => letter_key('F', param, modes.app_cursor),
        KeyCode::Insert => tilde_key(2, param),
        KeyCode::Delete => tilde_key(3, param),
        KeyCode::PageUp => tilde_key(5, param),
        KeyCode::PageDown => tilde_key(6, param),
        KeyCode::F(n @ 1..=4) => {
            let letter = char::from(b'P' + n - 1);
            match param {
                None => format!("\x1bO{letter}"),
                Some(param) => format!("\x1b[1;{param}{letter}"),
            }
        }
        KeyCode::F(n @ 5..=12) => {
            let number = [15, 17, 18, 19, 20, 21, 23, 24][usize::from(n - 5)];
            tilde_key(number, param)
        }
        _ => return None,
    };
    Some(text.into_bytes())
}

/// `CSI letter` (or `SS3 letter` in application cursor mode), or
/// `CSI 1 ; param letter` with modifiers.
fn letter_key(letter: char, param: Option<u8>, app_cursor: bool) -> String {
    match param {
        Some(param) => format!("\x1b[1;{param}{letter}"),
        None if app_cursor => format!("\x1bO{letter}"),
        None => format!("\x1b[{letter}"),
    }
}

/// `CSI number ~`, or `CSI number ; param ~` with modifiers.
fn tilde_key(number: u8, param: Option<u8>) -> String {
    match param {
        Some(param) => format!("\x1b[{number};{param}~"),
        None => format!("\x1b[{number}~"),
    }
}

/// Ctrl+`: back to CHAT.
fn is_leave_key(key: KeyEvent) -> bool {
    key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('`')
}

/// Ctrl+Shift+V, Cmd+V or Shift+Insert: paste. Ctrl+V alone is the
/// program's (vim's block selection, the shell's quoted insert).
fn is_terminal_paste_key(key: KeyEvent) -> bool {
    let ctrl_shift = key
        .modifiers
        .contains(KeyModifiers::CONTROL | KeyModifiers::SHIFT);
    let sup = key.modifiers.contains(KeyModifiers::SUPER);
    match key.code {
        KeyCode::Char('v' | 'V') => ctrl_shift || sup,
        KeyCode::Insert => key.modifiers == KeyModifiers::SHIFT,
        _ => false,
    }
}

/// Ctrl+Shift+C or Cmd+C: copy the selection. Ctrl+C alone interrupts.
fn is_terminal_copy_key(key: KeyEvent) -> bool {
    let ctrl_shift = key
        .modifiers
        .contains(KeyModifiers::CONTROL | KeyModifiers::SHIFT);
    let sup = key.modifiers.contains(KeyModifiers::SUPER);
    matches!(key.code, KeyCode::Char('c' | 'C')) && (ctrl_shift || sup)
}

impl App {
    /// Send `key` to the shell on screen, unless the tab keeps it.
    /// Returns whether the key was the terminal's.
    pub(in crate::app) fn pty_key(&mut self, key: KeyEvent) -> bool {
        if !self.terminal_takes_keys() {
            return false;
        }
        if is_leave_key(key) {
            self.show_chat_tab(ChatTab::Chat);
            return true;
        }
        if is_terminal_paste_key(key) {
            self.request_paste();
            return true;
        }
        if is_terminal_copy_key(key) {
            self.request_copy();
            return true;
        }
        let Some(session) = self.live_terminal().cloned() else {
            return false;
        };
        if !session.is_running() {
            if key.code == KeyCode::Enter {
                self.restart_pty();
            }
            return true;
        }
        let Some(bytes) = encode_key(key, session.modes()) else {
            // Super's keys are the app's.
            return !key.modifiers.contains(KeyModifiers::SUPER);
        };
        let seen = session.output_count();
        if session.write(&bytes).is_err() {
            self.restart_pty();
            return true;
        }
        let _ = session.wait_for_output(seen, ECHO_WAIT);
        self.ticks.redraw = true;
        true
    }
}
