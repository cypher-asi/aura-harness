//! The phone view: below [`BREAKPOINT`] logical pixels across, the
//! window shows the phone app (`aura-mobile`) in place of the desktop,
//! under the tab bar, and goes back to the desktop once it is wide again
//! (`docs/native-app.md`, "The phone view in the desktop window").
//!
//! It is the phone app itself, not a copy: an [`aura_mobile::App`] in
//! its local mode, laid out in points and painted through the window's
//! zui painter at the display's scale. What it shows is what the phone
//! link would publish: a [`Projection`] of every command the session
//! sends the window, kept whether the view shows or not, so it is ready
//! the moment the window turns narrow. What it asks for (a message, an
//! approval's answer, a stop) reaches the session as the same events the
//! phone link sends ([`Projection::command`]).
//!
//! # Invariants
//!
//! - The breakpoint is in logical pixels (the window's pixels over the
//!   display's scale), so a window turns narrow at the same size on
//!   every display.
//! - While the view shows, no key, wheel or press under the tab bar
//!   reaches the terminal UIs; the tab bar and the window's edges still
//!   move and resize the frameless window.
//! - The terminal UIs keep taking commands and ticking behind it, so the
//!   desktop is as it should be when the window is wide again.

mod input;
mod paint;
#[cfg(test)]
mod tests;

use super::Shell;
use crate::scene::{Layers, Scene};
use aura_app::phone_link::Projection;
use aura_ui::events::UiCommand;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// The widest the window is, in logical pixels, while it shows the phone
/// view: under it the desktop's three columns no longer fit.
pub const BREAKPOINT: f32 = 670.0;

/// What the phone view's channel list is headed with.
const TITLE: &str = "Channels";

/// Whether a window `width` pixels across, `scale` of them to a logical
/// pixel, shows the phone view.
pub fn narrow(width: f32, scale: f32) -> bool {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    width / scale < BREAKPOINT
}

/// The phone view and what it is drawn from.
pub(super) struct Phone {
    app: aura_mobile::App,
    projection: Projection,
    /// The projection's version the app was last given
    given: Option<u64>,
    /// Whether the window is narrow, so the view shows
    pub(super) shown: bool,
    /// The channel the view showed after the last input, to open it in
    /// the tab in front when it changes
    channel: Option<String>,
    /// Where the pointer is, in points, while over the view
    pointer: Option<zui::Point>,
    scene: Scene,
    layers: Layers,
    bar: Layers,
}

impl Default for Phone {
    fn default() -> Self {
        Self {
            app: aura_mobile::App::local(),
            projection: Projection::default(),
            given: None,
            shown: false,
            channel: None,
            pointer: None,
            scene: Scene::default(),
            layers: Layers::default(),
            bar: Layers::default(),
        }
    }
}

impl Phone {
    /// Take in a command the session sent the window; whether the view
    /// would look different for it.
    pub(super) fn apply(&mut self, command: &UiCommand) -> bool {
        let before = self.projection.version();
        self.projection.apply(command);
        self.projection.version() != before
    }

    /// Give the app the projection, when it changed since it was last
    /// given.
    fn give_state(&mut self) {
        let version = self.projection.version();
        if self.given == Some(version) {
            return;
        }
        self.given = Some(version);
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
            });
        self.app
            .set_local_state(self.projection.state(TITLE, now_ms));
    }
}

impl Shell {
    /// The window is `width` pixels across at the display's scale now:
    /// show or hide the phone view. Turning narrow starts it on the
    /// channel open in the tab in front, if one is.
    pub(super) fn fit_phone(&mut self) {
        let shown = narrow(self.window.width, self.scale);
        if shown == self.phone.shown {
            return;
        }
        self.phone.shown = shown;
        self.dirty = true;
        if !shown {
            return;
        }
        // The desktop's own overlays aren't drawn while narrow.
        self.close_overview(Instant::now());
        self.phone.give_state();
        let open = self.tabs.front().tui.open_channel_id().map(str::to_string);
        self.phone.app.show_channel(open.as_deref());
        self.phone.channel = open;
    }

    /// A command from the session for the phone view, before the tabs
    /// take it: a frame when the view shows and it changed what it shows.
    pub(super) fn phone_command(&mut self, command: &UiCommand) {
        let changed = self.phone.apply(command);
        self.dirty |= changed && self.phone.shown;
    }

    /// Approvals the tabs answered close in the view too.
    fn phone_observe(&mut self) {
        for answer in self.tabs.take_answers() {
            self.phone.projection.observe(&answer);
        }
    }

    /// After input in the phone view: send the session what the view
    /// asked for, open the channel it went to in the tab in front, and
    /// ask for a frame.
    pub(super) fn phone_settle(&mut self) {
        for command in self.phone.app.take_commands() {
            let Some(applied) = self.phone.projection.command(command) else {
                continue;
            };
            if let Some(close) = applied.close {
                self.tabs.apply(close);
            }
            self.tabs.send_unrouted(applied.event);
        }
        let shown = self.phone.app.shown_channel().map(str::to_string);
        if shown != self.phone.channel {
            if let Some(id) = &shown {
                self.tabs.front_mut().tui.open_channel_by_id(id);
            }
            self.phone.channel = shown;
        }
        self.tabs.forward_events();
        self.dirty = true;
    }

    /// The phone view's frame: the tab bar across the top and the phone
    /// app under it.
    pub(super) fn phone_frame(&mut self, now: Instant) -> &Scene {
        self.phone_observe();
        self.phone.give_state();
        let pad = self.metrics.pad;
        self.lay_out_bar(pad, (self.window.width - 2.0 * pad).max(0.0));
        self.compose_phone();
        self.dirty = false;
        self.motion = false;
        self.glide.moved = false;
        self.drawn = now;
        &self.phone.scene
    }
}
