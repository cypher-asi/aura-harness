//! The window's side of input methods (`shell/ime.rs`): allowing one
//! while the input box is drawn natively, placing its candidate window
//! by the caret, and handing its events to the shell.
//!
//! What to tell the system is worked out apart from the window
//! ([`ImeState::requests`]), so tests check it without one. X11 takes
//! only a spot for the candidate window and puts the window's top
//! there, so it is given the caret's bottom; the others take the caret's
//! rectangle and keep their window clear of it, above or below.

use super::super::Shell;
use crate::geom::{Point, Size};
use std::time::Instant;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::Ime;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// What the window last told the system of input methods.
#[derive(Default)]
pub struct ImeState {
    allowed: bool,
    area: Option<(Point, Size)>,
    /// Whether the system takes a spot only (X11), once known
    spot_only: Option<bool>,
}

/// What to tell the system this time, if anything.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ImeRequests {
    /// Allow or stop allowing an input method
    pub allow: Option<bool>,
    /// Where the candidate window goes: a spot and the size of the
    /// caret, in the window's pixels
    pub area: Option<(Point, Size)>,
}

impl ImeState {
    /// Allow an input method while the shell wants one, and keep its
    /// candidate window by the caret.
    pub fn follow(&mut self, window: &Window, shell: &Shell) {
        let spot_only = *self.spot_only.get_or_insert_with(|| takes_a_spot(window));
        let asked = self.requests(shell.wants_ime(), shell.ime_area(), spot_only);
        if let Some(allow) = asked.allow {
            window.set_ime_allowed(allow);
        }
        if let Some((at, size)) = asked.area {
            window.set_ime_cursor_area(
                PhysicalPosition::new(at.x, at.y),
                PhysicalSize::new(size.width, size.height),
            );
        }
    }

    /// What to tell the system while the shell `wants` an input method
    /// and painted its caret at `area`: only what changed since it was
    /// last told. With `spot_only`, the area's spot is the caret's
    /// bottom.
    pub fn requests(
        &mut self,
        wants: bool,
        area: Option<(Point, Size)>,
        spot_only: bool,
    ) -> ImeRequests {
        let mut asked = ImeRequests::default();
        if wants != self.allowed {
            asked.allow = Some(wants);
            self.allowed = wants;
            // A system allowing it again has forgotten where it was.
            self.area = None;
        }
        let area = area.filter(|_| wants).map(|(at, size)| {
            let at = if spot_only {
                Point::new(at.x, at.y + size.height)
            } else {
                at
            };
            (at, size)
        });
        if area != self.area {
            asked.area = area;
            self.area = area;
        }
        asked
    }
}

/// Whether `window` is an X11 one, whose input method takes a spot only.
fn takes_a_spot(window: &Window) -> bool {
    window.window_handle().is_ok_and(|handle| {
        matches!(
            handle.as_raw(),
            RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)
        )
    })
}

/// Hand `ime`, an input method's event heard at `now`, to `shell`.
pub fn heard(shell: &mut Shell, ime: Ime, now: Instant) {
    match ime {
        Ime::Preedit(text, cursor) => shell.ime_preedit(text, cursor.map(|(start, _)| start)),
        Ime::Commit(text) => shell.ime_commit(&text, now),
        // Composing starts afresh, or ends whatever it was.
        Ime::Enabled | Ime::Disabled => shell.ime_reset(),
    }
}

impl ImeState {
    /// A key went down at `now`, heard raw, apart from the window's keys.
    /// On X11 an input method takes the keys while it composes and ibus
    /// says nothing when Escape cancels, so an Escape here may be the
    /// composition's end ([`Shell::ime_escape_heard`]). Elsewhere the
    /// input method says so itself.
    pub fn raw_key(&self, shell: &mut Shell, key: PhysicalKey, now: Instant) {
        if self.spot_only == Some(true) && key == PhysicalKey::Code(KeyCode::Escape) {
            shell.ime_escape_heard(now);
        }
    }
}

#[cfg(test)]
mod tests;
