//! The dock: one icon per app in the footer lane under the left panel,
//! which brings the app clicked to the front.
//!
//! ```text
//! └──────────────┘ └──────────────────────────────────────┘
//!   ⌂▓   ☺    ⚙     qwen3:4b · auto thinking        ● Ready
//! ```
//!
//! Each cell is a square icon-only button (`Button::square`). A front
//! end that draws icons itself paints them over the cells
//! [`App::dock_chrome`] gives, the way it paints the tab icons.

use super::{App, ShellApp, ShellHover};
use crate::app::contains;
use ratatui::layout::Rect;

/// A dock cell as drawn this frame, for a front end that paints the
/// icons itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DockCell {
    /// The app the cell brings to the front; [`ShellApp::label`] names
    /// it, since the cell shows the icon alone
    pub app: ShellApp,
    /// The cell on the footer row: a square icon-only button, the small
    /// icon's two columns by one row, the grid's square, the same for
    /// every cell; the icon is drawn at the small icon's size in it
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
