//! The app shell: Home, Profile, Dev and Settings, and the dock, their
//! icons in the footer lane under the left panel, that switches between
//! them.
//!
//! - **Home** is the agents panel, the chat and the right column, as
//!   they have always been.
//! - **Profile**, **Dev** and **Settings** each list their areas in the
//!   left panel and show the chosen area's page in one main panel that
//!   runs down to the footer: no input, plan bar, queue or right column.
//!   Dev's one area, Features, is the release feed (`app::dev`).
//!
//! Leaving Home keeps everything it had (the agent on screen, the app in
//! front, the chat's scroll), so coming back shows exactly what was there;
//! only the context menu and the confirmations waiting on a key are put
//! away. Profile, Dev and Settings each keep the area and row they were
//! left on. The app always starts on Home; the app in front is not saved
//! between runs.
//!
//! Switching: a click on a dock cell, Alt+Shift+H, P, D or S, the
//! `/home`, `/profile`, `/dev` and `/settings [area]` commands, and Esc
//! in Profile, Dev or Settings, which goes back to Home.

mod dock;
mod keys;
mod mouse;
mod page;

#[cfg(test)]
mod tests;

pub use dock::DockCell;
pub(crate) use page::{on_off_row, PageRow, RowAction, RowKind, ScreenFocus, Step};

use super::App;
use aura_ui::icon::Icon;
use ratatui::layout::Rect;

/// The apps of the dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShellApp {
    /// Channels, projects, agents and the chat: the main experience.
    #[default]
    Home,
    /// The notes: their folders, the note open, its sidekick.
    Notes,
    /// Who is signed in, their plans, model and activity.
    Profile,
    /// What the team ships: the release feed (Features).
    Dev,
    /// Every setting the UI can change, by area.
    Settings,
}

impl ShellApp {
    /// How many apps the dock holds.
    pub const COUNT: usize = 5;

    /// Every app, in the dock's order, left to right: Notes right of
    /// Home, Dev just left of Settings.
    pub const ALL: [Self; Self::COUNT] = [
        Self::Home,
        Self::Notes,
        Self::Profile,
        Self::Dev,
        Self::Settings,
    ];

    /// The app's name, as the title bars show it. The dock shows the
    /// icon alone and writes no name, not even under the pointer.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Home => "HOME",
            Self::Notes => "NOTES",
            Self::Profile => "PROFILE",
            Self::Dev => "DEV",
            Self::Settings => "SETTINGS",
        }
    }

    /// The app's icon in the dock, from the shared Carbon set.
    #[must_use]
    pub const fn icon(self) -> Option<Icon> {
        match self {
            Self::Home => Some(Icon::Home),
            Self::Notes => Some(Icon::File),
            Self::Profile => Some(Icon::User),
            Self::Dev => Some(Icon::Code),
            Self::Settings => Some(Icon::Settings),
        }
    }

    /// The letter that, with Alt+Shift, brings the app to the front.
    #[must_use]
    pub const fn key(self) -> char {
        match self {
            Self::Home => 'h',
            Self::Notes => 'n',
            Self::Profile => 'p',
            Self::Dev => 'd',
            Self::Settings => 's',
        }
    }

    /// Its place in [`Self::ALL`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Home => 0,
            Self::Notes => 1,
            Self::Profile => 2,
            Self::Dev => 3,
            Self::Settings => 4,
        }
    }

    /// Whether it is Home.
    #[must_use]
    pub const fn is_home(self) -> bool {
        matches!(self, Self::Home)
    }
}

/// Where Profile, Dev or Settings is: the area picked in the left panel, the
/// row picked on its page, and which of the two takes the arrow keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Screen {
    pub(crate) area: usize,
    pub(crate) row: usize,
    pub(crate) focus: ScreenFocus,
}

/// Where the shell drew its parts this frame, for clicks and hover.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ShellAreas {
    /// The dock's cells, one per app in [`ShellApp::ALL`]'s order, when
    /// the dock is drawn
    pub(crate) dock: [Option<Rect>; ShellApp::COUNT],
    /// The left panel's area rows, each with its area's index
    pub(crate) list: Vec<(Rect, usize)>,
    /// The page's rows that can be picked, each with its row's index
    pub(crate) page: Vec<(Rect, usize)>,
}

/// What the pointer is over in the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ShellHover {
    Dock(ShellApp),
    Area(usize),
    Row(usize),
}

/// The app in front, where Profile, Dev and Settings were left, and
/// where the shell's parts were drawn.
#[derive(Debug, Default)]
pub(crate) struct ShellState {
    pub(crate) app: ShellApp,
    pub(crate) profile: Screen,
    /// What Notes shows
    pub(crate) notes: crate::app::notes::NotesState,
    pub(crate) dev: Screen,
    pub(crate) settings: Screen,
    /// Profile › Billing's read and scroll
    pub(crate) billing: crate::app::profile::billing::BillingPage,
    /// What Dev's Features page holds: the release feed
    pub(crate) feed: super::dev::DevState,
    pub(crate) areas: ShellAreas,
    pub(crate) hover: Option<ShellHover>,
}

impl App {
    /// The app in front.
    #[must_use]
    pub const fn shell_app(&self) -> ShellApp {
        self.shell.app
    }

    /// Bring `app` to the front. Leaving Home puts away its context menu
    /// and the confirmations waiting on a key; everything else it shows
    /// is kept for coming back.
    pub fn switch_shell_app(&mut self, app: ShellApp) {
        if app == self.shell.app {
            return;
        }
        if self.on_plans_page() {
            self.leave_grok_sign_in();
        }
        if self.shell.app.is_home() {
            self.context_menu = None;
            self.clear_pending_confirmations();
            self.clear_selection();
        }
        if self.shell.app == ShellApp::Notes {
            self.leave_notes();
        }
        self.account.pending_unlink = None;
        self.shell.app = app;
        self.shell.hover = None;
        self.shell.areas.list.clear();
        self.shell.areas.page.clear();
        if app == ShellApp::Dev {
            self.open_release_feed();
        }
        if app == ShellApp::Notes {
            self.open_notes();
        }
        self.show_billing();
        self.request_redraw();
    }

    /// Bring the next app in the dock to the front, or the one before it
    /// when `forward` is false; the ends wrap around.
    pub fn cycle_shell_app(&mut self, forward: bool) {
        let count = ShellApp::ALL.len();
        let at = self.shell.app.index();
        let next = if forward {
            (at + 1) % count
        } else {
            (at + count - 1) % count
        };
        self.switch_shell_app(ShellApp::ALL[next]);
    }

    /// Where Profile, Dev or Settings is, for the app in front; `None` on
    /// Home.
    pub(crate) const fn shell_screen(&self) -> Option<&Screen> {
        match self.shell.app {
            ShellApp::Home | ShellApp::Notes => None,
            ShellApp::Profile => Some(&self.shell.profile),
            ShellApp::Dev => Some(&self.shell.dev),
            ShellApp::Settings => Some(&self.shell.settings),
        }
    }

    pub(crate) fn shell_screen_mut(&mut self) -> Option<&mut Screen> {
        match self.shell.app {
            ShellApp::Home | ShellApp::Notes => None,
            ShellApp::Profile => Some(&mut self.shell.profile),
            ShellApp::Dev => Some(&mut self.shell.dev),
            ShellApp::Settings => Some(&mut self.shell.settings),
        }
    }

    /// What the pointer is over in the shell.
    pub(crate) const fn shell_hover(&self) -> Option<ShellHover> {
        self.shell.hover
    }

    /// Forget where the shell's parts were drawn, at the start of a frame.
    pub(crate) fn clear_shell_areas(&mut self) {
        self.shell.areas = ShellAreas::default();
    }

    /// Record where the dock's cells were drawn this frame.
    pub(crate) fn set_dock_areas(&mut self, cells: [Option<Rect>; ShellApp::COUNT]) {
        self.shell.areas.dock = cells;
    }

    /// Record where the left panel's area rows and the page's rows were
    /// drawn this frame.
    pub(crate) fn set_shell_rows(&mut self, list: Vec<(Rect, usize)>, page: Vec<(Rect, usize)>) {
        self.shell.areas.list = list;
        self.shell.areas.page = page;
    }

    /// Put away the confirmations that wait on a key, which the keys of
    /// another app must not answer.
    fn clear_pending_confirmations(&mut self) {
        self.pending.delete = None;
        self.pending.remove_project = None;
        self.pending.archive_channel = None;
        self.pending.agent_action = None;
        self.pending.clear_queue_history = None;
        self.pending.runner_move = None;
    }
}
