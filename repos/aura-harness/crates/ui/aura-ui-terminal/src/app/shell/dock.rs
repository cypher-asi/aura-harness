//! The dock: a framed box at the bottom of the left column, one cell per
//! app, which brings the app clicked to the front.
//!
//! ```text
//! ┌──────────┬──────────┬──────────┐
//! │ ⌂ HOME   │ ◉ PROFILE│ ⚙ SETTINGS│
//! └──────────┴──────────┴──────────┘
//! ```
//!
//! A front end that draws icons itself paints them over the cells
//! [`App::dock_chrome`] gives, the way it paints the tab icons.

use super::{App, ShellApp, ShellHover};
use crate::app::contains;
use ratatui::layout::Rect;

/// The icon of an app in the dock. Each maps to a Carbon icon (`home`,
/// `user--avatar`, `settings`) for front ends that draw them; the
/// terminal draws [`Self::glyph`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockIcon {
    Home,
    Profile,
    Settings,
}

impl DockIcon {
    /// The glyph the terminal draws, one column wide.
    #[must_use]
    pub const fn glyph(self) -> &'static str {
        match self {
            Self::Home => "⌂",
            Self::Profile => "◉",
            Self::Settings => "⚙",
        }
    }

    /// The Carbon icon's name.
    #[must_use]
    pub const fn carbon_name(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Profile => "user--avatar",
            Self::Settings => "settings",
        }
    }
}

/// A dock cell as drawn this frame, for a front end that paints the
/// icons itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DockCell {
    pub app: ShellApp,
    /// The cell's columns and its row, inside the dock's frame; the
    /// terminal centers the icon and label in it
    pub area: Rect,
    /// Whether the app is in front
    pub active: bool,
    /// Whether the pointer is over it
    pub hovered: bool,
}

impl App {
    /// The dock's cells as drawn this frame; empty while the dock is not
    /// drawn.
    #[must_use]
    pub fn dock_chrome(&self) -> Vec<DockCell> {
        ShellApp::ALL
            .into_iter()
            .zip(self.shell.areas.dock)
            .filter_map(|(app, area)| {
                let area = area?;
                Some(DockCell {
                    app,
                    area,
                    active: app == self.shell.app,
                    hovered: self.shell.hover == Some(ShellHover::Dock(app)),
                })
            })
            .collect()
    }

    /// The app whose dock cell is at a screen cell.
    pub(crate) fn dock_app_at(&self, column: u16, row: u16) -> Option<ShellApp> {
        ShellApp::ALL
            .into_iter()
            .zip(self.shell.areas.dock)
            .find(|&(_, area)| contains(area, column, row))
            .map(|(app, _)| app)
    }
}
