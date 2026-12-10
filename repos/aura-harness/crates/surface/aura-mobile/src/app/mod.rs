//! [`App`]: the phone app's state, what each tap and keystroke does to
//! it, and its frame. The host (the iPhone's UIKit view, or the preview
//! window) feeds it input and draws [`App::render`]'s frame.

mod act;
mod local;
mod render;

pub use local::LOCAL_DESKTOP;
pub use render::{Control, ControlKind};

use crate::keys::Field;
use crate::store::SessionStore;
use crate::worker::{Origins, Update, Work, Worker};
use crate::zid::Session;
use aura_ui_relay::{Channel, Device};
use std::time::Instant;
use uuid::Uuid;
use zui::kit::TextInputState;
use zui::Frame;

/// Where the app is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Screen {
    SignIn,
    /// The desktops sharing with this account
    Desktops,
    /// One desktop's channels
    Channels(Uuid),
    /// One channel's timeline
    Channel(Uuid, String),
}

/// How the app is started.
#[derive(Debug, Clone)]
pub struct Options {
    /// aura-api's origin; hosts default it to [`DEFAULT_API`]
    pub api: String,
    /// zauth's origin, where the app signs in with zID; empty is
    /// [`crate::ZAUTH_URL`]
    pub zauth: String,
    /// The fixture, with no network
    pub demo: bool,
    /// The host puts its own text fields over the drawn ones (the
    /// iPhone), so the app draws their boxes but not their words
    pub native_fields: bool,
}

/// Where commands go: aura-api, the demo's fixture, the desktop the app
/// is drawn in ([`App::local`]), or nowhere when the host named no
/// aura-api.
enum Backend {
    Network(Worker),
    Demo,
    /// The commands the desktop is yet to take ([`App::take_commands`])
    Local(Vec<aura_ui_relay::Command>),
    Offline,
}

/// The phone app.
pub struct App {
    backend: Backend,
    store: Box<dyn SessionStore>,
    pub(crate) screen: Screen,
    pub(crate) email: TextInputState,
    pub(crate) password: TextInputState,
    pub(crate) composer: TextInputState,
    pub(crate) focus: Option<Field>,
    /// Who is signed in, by name
    pub(crate) user: Option<String>,
    pub(crate) desktops: Vec<Device>,
    /// Whether the desktops have been read since signing in
    pub(crate) loaded: bool,
    pub(crate) notice: Option<String>,
    pub(crate) signing_in: bool,
    /// Points the timeline is scrolled up from its newest entry
    pub(crate) scroll: f32,
    /// How far the timeline is moved up to show its newest entries
    pub(crate) timeline_offset: f32,
    pub(crate) native_fields: bool,
    pub(crate) frame: Frame,
    pub(crate) started: Instant,
    changed: bool,
}

/// aura-api's production origin, which hosts use when none is named.
pub const DEFAULT_API: &str = "https://api.aura.ai";

/// What the sign-in screen says when the host names no aura-api.
pub(crate) const NO_API: &str =
    "This build names no aura-api address (AURA_API_URL), so it can't sign in.";

impl App {
    /// Start, signed in with the session `store` kept, if any.
    #[must_use]
    pub fn new(options: &Options, store: Box<dyn SessionStore>) -> Self {
        let backend = if options.demo {
            Backend::Demo
        } else if options.api.trim().is_empty() {
            Backend::Offline
        } else {
            Backend::Network(Worker::start(&Origins {
                api: options.api.trim(),
                zauth: match options.zauth.trim() {
                    "" => crate::ZAUTH_URL,
                    zauth => zauth,
                },
            }))
        };
        let mut app = Self {
            backend,
            store,
            screen: Screen::SignIn,
            email: TextInputState::default(),
            password: TextInputState::default(),
            composer: TextInputState::default(),
            focus: None,
            user: None,
            desktops: Vec::new(),
            loaded: false,
            notice: None,
            signing_in: false,
            scroll: 0.0,
            timeline_offset: 0.0,
            native_fields: options.native_fields,
            frame: Frame::default(),
            started: Instant::now(),
            changed: true,
        };
        app.start();
        app
    }

    fn start(&mut self) {
        match &self.backend {
            Backend::Demo => {
                self.user = Some("Demo".to_string());
                self.desktops = crate::demo::desktops();
                self.loaded = true;
                self.screen = Screen::Channels(crate::demo::DESKTOP);
            }
            Backend::Offline => self.notice = Some(NO_API.to_string()),
            Backend::Local(_) => {}
            Backend::Network(worker) => {
                if let Some(session) = self.store.load() {
                    self.signing_in = true;
                    worker.send(Work::Restore(session));
                }
            }
        }
    }

    /// Take in what the network did; whether the frame changed.
    pub fn poll(&mut self) -> bool {
        let updates = match &self.backend {
            Backend::Network(worker) => worker.updates(),
            Backend::Demo | Backend::Local(_) | Backend::Offline => Vec::new(),
        };
        for update in updates {
            self.update(update);
        }
        std::mem::take(&mut self.changed)
    }

    fn update(&mut self, update: Update) {
        self.changed = true;
        match update {
            Update::SignedIn(session) => self.signed_in(&session),
            Update::Renewed(session) => self.store.save(&session),
            Update::SignInFailed(why) => {
                self.signing_in = false;
                self.notice = Some(why);
            }
            Update::SignedOut(why) => self.signed_out(why),
            Update::Desktops(desktops) => self.set_desktops(desktops),
            Update::Sent => {}
            Update::Failed(why) => self.notice = Some(why),
        }
    }

    fn signed_in(&mut self, session: &Session) {
        self.store.save(session);
        self.signing_in = false;
        self.user = Some(session.name().to_string());
        self.password = TextInputState::default();
        self.notice = None;
        if self.screen == Screen::SignIn {
            self.screen = Screen::Desktops;
        }
    }

    fn signed_out(&mut self, why: Option<String>) {
        self.store.clear();
        self.user = None;
        self.desktops.clear();
        self.loaded = false;
        self.signing_in = false;
        self.screen = Screen::SignIn;
        self.notice = why;
    }

    fn set_desktops(&mut self, desktops: Vec<Device>) {
        let first = !self.loaded;
        self.desktops = desktops;
        self.loaded = true;
        self.notice = None;
        // With one desktop there is nothing to choose.
        if let (true, [only]) = (first && self.screen == Screen::Desktops, &self.desktops[..]) {
            self.screen = Screen::Channels(only.device_id);
        }
    }

    /// The app came to the front or went to the back: it polls only in
    /// front.
    pub fn set_foreground(&mut self, foreground: bool) {
        if let Backend::Network(worker) = &self.backend {
            worker.send(Work::Watch(foreground));
            if foreground {
                worker.send(Work::Refresh);
            }
        }
    }

    /// The field being typed in, so the host shows the keyboard.
    #[must_use]
    pub const fn focused(&self) -> Option<Field> {
        self.focus
    }

    /// Where the app is.
    #[must_use]
    pub const fn screen(&self) -> &Screen {
        &self.screen
    }

    /// The desktop `id`, if it is sharing.
    pub(crate) fn desktop(&self, id: Uuid) -> Option<&Device> {
        self.desktops.iter().find(|d| d.device_id == id)
    }

    /// The channel `id` of desktop `desktop`.
    pub(crate) fn channel(&self, desktop: Uuid, id: &str) -> Option<&Channel> {
        let device = self.desktop(desktop)?;
        device.state.channels.iter().find(|c| c.id == id)
    }

    /// The text of `field`.
    #[must_use]
    pub fn field_text(&self, field: Field) -> &str {
        &self.input(field).text
    }

    pub(crate) const fn input(&self, field: Field) -> &TextInputState {
        match field {
            Field::Email => &self.email,
            Field::Password => &self.password,
            Field::Composer => &self.composer,
        }
    }

    pub(crate) fn input_mut(&mut self, field: Field) -> &mut TextInputState {
        match field {
            Field::Email => &mut self.email,
            Field::Password => &mut self.password,
            Field::Composer => &mut self.composer,
        }
    }

    pub(crate) fn mark_changed(&mut self) {
        self.changed = true;
    }
}

#[cfg(test)]
mod tests;
