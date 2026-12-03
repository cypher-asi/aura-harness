//! The window's side of input methods (`shell/ime.rs`): allowing one
//! while the input box is drawn natively, placing its candidate window
//! by the caret, and handing its events to the shell.
//!
//! What to tell the system is worked out apart from the window
//! ([`ImeState::requests`]), so tests check it without one. The others
//! take the caret's rectangle and keep their window clear of it, above
//! or below. X11 takes only a spot: its input method puts a window's top
//! there, or, when the window doesn't fit under it on the screen, the
//! window's bottom (ibus). So the spot is the caret's bottom, which
//! keeps the windows that open under it off the text row, unless the
//! screen has too little room under the caret for any ([`CRAMPED_ROWS`]):
//! then all open above it, and the spot is the caret's top.

use super::super::Shell;
use crate::geom::{Point, Size};
use std::time::Instant;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::Ime;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// Under how many caret heights of room on the screen under the caret
/// X11's input method windows are taken to open above it: not even
/// ibus's smallest (a suggestion, about two and a half) fits under the
/// caret's bottom, so every one would be put above that and cover the
/// row. With more room the small ones, the most often shown, open under
/// the row, and only a tall candidate list goes over it
/// (`docs/desktop-native-chat-ime.md`, B2).
pub const CRAMPED_ROWS: f32 = 2.0;

/// What the window last told the system of input methods.
#[derive(Default)]
pub struct ImeState {
    allowed: bool,
    area: Option<(Point, Size)>,
    /// Whether the system takes a spot only (X11), once known
    spot_only: Option<bool>,
    /// Whether the input method is ibus over XIM, once known
    ibus: Option<bool>,
    /// The caret as last painted, and the room on the screen under it
    /// then, if known (X11 only)
    room_below: Option<((Point, Size), Option<f32>)>,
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
    pub fn follow(&mut self, window: &Window, shell: &mut Shell) {
        let spot_only = *self.spot_only.get_or_insert_with(|| takes_a_spot(window));
        let committed = shell.take_ime_committed();
        let restart = shell.take_ime_restart() || (committed && spot_only && self.is_ibus());
        let restarted = restart && self.restarted();
        if restarted {
            tracing::debug!("ime restarted");
            window.set_ime_allowed(false);
        }
        let area = shell.ime_area();
        if spot_only {
            self.measure_room(window, area);
        }
        let asked = self.requests(shell.wants_ime(), area, spot_only);
        if let Some(allow) = asked.allow {
            window.set_ime_allowed(allow);
        }
        if let Some((at, size)) = asked.area {
            window.set_ime_cursor_area(
                PhysicalPosition::new(at.x, at.y),
                PhysicalSize::new(size.width, size.height),
            );
        }
        if restarted {
            // winit on X11 acts on these only as it handles the display's
            // next event, and a key typed before then would go to the
            // old context; the title, set again, is such an event now.
            window.set_title(super::TITLE);
        }
    }

    /// Start the input method afresh, its composition ended without
    /// its saying so: whether one was allowed, so the window stops
    /// allowing it now and [`Self::requests`] allows it again. On X11 that
    /// is a new input context, which ibus composes in as before, and
    /// winit stops taking every key as a commit.
    pub fn restarted(&mut self) -> bool {
        let was = std::mem::take(&mut self.allowed);
        self.area = None;
        was
    }

    /// Whether the input method is ibus over XIM, which says a
    /// composition started but never that it ended, and draws the next
    /// one in a window of its own once winit, which ends it on a commit,
    /// drops what it draws. So after a commit it is started afresh too.
    fn is_ibus(&mut self) -> bool {
        *(self.ibus).get_or_insert_with(|| xim_is_ibus(std::env::var("XMODIFIERS").ok().as_deref()))
    }

    /// Note the room on the screen under `area`, the caret, when it
    /// moved: asking the window takes a round trip to the display.
    fn measure_room(&mut self, window: &Window, area: Option<(Point, Size)>) {
        let Some(area) = area else {
            return;
        };
        if self.room_below.is_some_and(|(caret, _)| caret == area) {
            return;
        }
        let (at, size) = area;
        self.room_below = Some((area, room_below(window, at.y + size.height)));
    }

    /// What to tell the system while the shell `wants` an input method
    /// and painted its caret at `area`: only what changed since it was
    /// last told. With `spot_only`, the area's spot is the caret's
    /// bottom, or its top where the screen is cramped under it.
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
            let room = (self.room_below)
                .filter(|(caret, _)| *caret == (at, size))
                .and_then(|(_, room)| room);
            let cramped = room.is_some_and(|room| room < size.height * CRAMPED_ROWS);
            let at = if spot_only && !cramped {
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

/// The room on the screen under `y` of `window`'s inside, in pixels, if
/// the system says where the window and its screen are.
#[allow(clippy::cast_precision_loss)]
fn room_below(window: &Window, y: f32) -> Option<f32> {
    let top = window.inner_position().ok()?.y;
    let screen = window.current_monitor()?;
    let bottom = i64::from(screen.position().y) + i64::from(screen.size().height);
    Some((bottom - i64::from(top)) as f32 - y)
}

/// Whether `modifiers`, X11's `XMODIFIERS`, picks ibus as the XIM
/// server.
fn xim_is_ibus(modifiers: Option<&str>) -> bool {
    modifiers.is_some_and(|modifiers| {
        (modifiers.split('@'))
            .filter_map(|part| part.strip_prefix("im="))
            .any(|server| server.trim() == "ibus")
    })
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
    // Lengths only: what is typed is the user's.
    match &ime {
        Ime::Preedit(text, cursor) => {
            tracing::debug!(chars = text.chars().count(), ?cursor, "ime preedit");
        }
        Ime::Commit(text) => tracing::debug!(chars = text.chars().count(), "ime commit"),
        Ime::Enabled | Ime::Disabled => tracing::debug!(?ime, "ime"),
    }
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
            tracing::debug!("ime escape heard raw");
            shell.ime_escape_heard(now);
        }
    }
}

#[cfg(test)]
mod tests;
