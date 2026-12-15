//! Which of the app's top-level panels draw their border lines: each
//! panel has its own choice, all on by default.
//!
//! The sections inside the main panel (the plan bar, the to-do drawer,
//! the benchmark panel and the queue) are not panels of their own here:
//! they follow the main panel's choice, except that each keeps the rule
//! on top of it whatever the choice is.

use serde::{Deserialize, Serialize};

/// A top-level panel the app draws with a border.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum BorderPanel {
    /// The left column: the agents panel, or the areas of Settings and
    /// Profile
    Left,
    /// The chat column: the chat, what opens over it, the sections and
    /// the input under it, a Settings page and a workflow's canvas
    Main,
    /// The upper panel of the right column, KERNEL and its tabs
    Kernel,
    /// The lower panel of the right column, or the whole column while a
    /// channel or a workflow is open
    Side,
}

impl BorderPanel {
    /// Every panel, in the order a settings page lists them.
    pub const ALL: [Self; 4] = [Self::Left, Self::Main, Self::Kernel, Self::Side];

    /// The name the user sees for the panel.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Left => "Left panel",
            Self::Main => "Main panel",
            Self::Kernel => "Kernel panel",
            Self::Side => "Side panel",
        }
    }
}

/// Whether each top-level panel draws its border lines. Off, a panel's
/// lines go blank but it keeps its size. A panel missing from a saved
/// file reads as on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelBorders {
    /// The left column
    pub left: bool,
    /// The chat column
    pub main: bool,
    /// The right column's upper panel
    pub kernel: bool,
    /// The right column's lower panel
    pub side: bool,
}

impl Default for PanelBorders {
    fn default() -> Self {
        Self::all(true)
    }
}

impl PanelBorders {
    /// Every panel on, or every panel off.
    #[must_use]
    pub const fn all(on: bool) -> Self {
        Self {
            left: on,
            main: on,
            kernel: on,
            side: on,
        }
    }

    /// Whether `panel` draws its border lines.
    #[must_use]
    pub const fn of(self, panel: BorderPanel) -> bool {
        match panel {
            BorderPanel::Left => self.left,
            BorderPanel::Main => self.main,
            BorderPanel::Kernel => self.kernel,
            BorderPanel::Side => self.side,
        }
    }

    /// These choices with `panel` turned `on` or off.
    #[must_use]
    pub const fn with(mut self, panel: BorderPanel, on: bool) -> Self {
        match panel {
            BorderPanel::Left => self.left = on,
            BorderPanel::Main => self.main = on,
            BorderPanel::Kernel => self.kernel = on,
            BorderPanel::Side => self.side = on,
        }
        self
    }

    /// Whether every panel draws its border lines.
    #[must_use]
    pub const fn all_on(self) -> bool {
        self.left && self.main && self.kernel && self.side
    }
}
