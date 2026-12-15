//! The app drawn inside the desktop's own window, when it is narrow
//! (`docs/native-app.md`, "The phone view in the desktop window"): no
//! sign-in and no network. The desktop feeds it its own state as the
//! phone link would publish it ([`App::set_local_state`]) and takes the
//! commands a phone would leave for it ([`App::take_commands`]).

use super::{App, Backend, Screen};
use crate::store::MemoryStore;
use aura_ui_relay::{Command, Device, DeviceState};
use uuid::Uuid;

/// The id the desktop's own state goes by in [`App::local`].
pub const LOCAL_DESKTOP: Uuid = Uuid::from_u128(0x0000_0000_0000_4000_8000_0000_0000_00de);

impl App {
    /// The app for the desktop it is drawn in, on its channel list.
    #[must_use]
    pub fn local() -> Self {
        let options = super::Options {
            api: String::new(),
            zauth: String::new(),
            demo: false,
            native_fields: false,
        };
        let mut app = Self::new(&options, Box::new(MemoryStore::default()));
        app.backend = Backend::Local(Vec::new());
        app.notice = None;
        app.loaded = true;
        app.screen = Screen::Channels(LOCAL_DESKTOP);
        app.set_local_state(DeviceState::default());
        app
    }

    /// Whether the app is drawn in its desktop ([`App::local`]).
    #[must_use]
    pub const fn is_local(&self) -> bool {
        matches!(self.backend, Backend::Local(_))
    }

    /// The desktop's state now, as its phone link would publish it.
    pub fn set_local_state(&mut self, state: DeviceState) {
        self.desktops = vec![Device {
            device_id: LOCAL_DESKTOP,
            state,
        }];
        self.mark_changed();
    }

    /// The commands the app left for its desktop since the last call, in
    /// order. Empty unless [`App::local`].
    pub fn take_commands(&mut self) -> Vec<Command> {
        match &mut self.backend {
            Backend::Local(waiting) => std::mem::take(waiting),
            _ => Vec::new(),
        }
    }

    /// Show the desktop's channel `id`, as a tap on its row would; the
    /// channel list when `id` is `None`.
    pub fn show_channel(&mut self, id: Option<&str>) {
        let Some(desktop) = self.shown_desktop() else {
            return;
        };
        let screen = match id {
            Some(id) => Screen::Channel(desktop, id.to_string()),
            None => Screen::Channels(desktop),
        };
        if self.screen != screen {
            self.screen = screen;
            self.scroll = 0.0;
            self.mark_changed();
        }
    }

    /// The channel on screen, by id.
    #[must_use]
    pub fn shown_channel(&self) -> Option<&str> {
        match &self.screen {
            Screen::Channel(_, id) => Some(id),
            _ => None,
        }
    }

    fn shown_desktop(&self) -> Option<Uuid> {
        match &self.screen {
            Screen::Channels(desktop) | Screen::Channel(desktop, _) => Some(*desktop),
            Screen::SignIn | Screen::Desktops => None,
        }
    }
}
