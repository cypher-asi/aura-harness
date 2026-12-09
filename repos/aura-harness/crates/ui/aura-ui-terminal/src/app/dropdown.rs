//! Dropdowns: the menu a button opens to pick one of a few choices,
//! through the app's one context menu (`context_menu`), so it is drawn,
//! stepped with the keys and closed (on a pick, Escape, any other key or
//! a press outside) as every menu is. The choices and which is current
//! are a [`Dropdown`]; what a pick sets is its [`DropdownKind`].
//!
//! A button that opens one calls [`App::open_dropdown`] with its kind,
//! its cells and its dropdown; a new kind adds its arm to
//! [`App::run_dropdown`].
//!
//! The footer's approval level is the first: `YOLO`, `xYOLO`, `ASK` or
//! `STRICT` as a text button, lit as the placement switch beside the
//! status is, that opens the four levels, the current one marked. Picking another
//! asks for it as `/approval` does; the label follows once the switch is
//! recorded.

use super::context_menu::{ContextMenu, MenuItem, MenuTarget};
use super::{contains, App, AppState, HoverTarget};
use crate::components::Dropdown;
use crate::mode_command::ApprovalLevel;
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

/// What a dropdown sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DropdownKind {
    /// The approval level of the agent on screen
    Approval,
    /// The file a chat link means, of the several its path matches
    FileMatch,
}

/// The approval menu's rows, xYOLO (YOLO without the folder's write
/// confinement) right below YOLO.
const APPROVAL_ROWS: [ApprovalLevel; 4] = [
    ApprovalLevel::Yolo,
    ApprovalLevel::Xyolo,
    ApprovalLevel::Ask,
    ApprovalLevel::Strict,
];

/// What the approval button, and its dropdown's row, read for `level`.
pub(crate) const fn approval_label(level: ApprovalLevel) -> &'static str {
    match level {
        ApprovalLevel::Yolo => "YOLO",
        // Lowercase x: the product's spelling of the name. Only the
        // label; `ApprovalLevel::name` (`xyolo`) is what gets typed and saved.
        ApprovalLevel::Xyolo => "xYOLO",
        ApprovalLevel::Ask => "ASK",
        ApprovalLevel::Strict => "STRICT",
    }
}

impl App {
    /// Open `dropdown` as a menu from `button`, the cells of the button
    /// that opens it, its current choice highlighted.
    pub(in crate::app) fn open_dropdown(
        &mut self,
        kind: DropdownKind,
        button: Rect,
        dropdown: Dropdown,
    ) {
        let items = (0..dropdown.len()).map(MenuItem::Choice).collect();
        let anchor = Dropdown::anchor(button);
        let mut menu = ContextMenu::new(MenuTarget::Dropdown(kind), items, anchor);
        menu.selected = dropdown.highlighted();
        menu.dropdown = Some(dropdown);
        self.context_menu = Some(menu);
    }

    /// Run `item` of a dropdown of `kind`, the menu already closed: set
    /// the choice it is, unless it is the current one.
    pub(in crate::app) fn run_dropdown_item(
        &mut self,
        kind: DropdownKind,
        dropdown: Option<&Dropdown>,
        item: MenuItem,
    ) {
        let MenuItem::Choice(index) = item else {
            return;
        };
        if let Some(choice) = dropdown.and_then(|dropdown| dropdown.pick(index)) {
            self.run_dropdown(kind, choice);
        }
    }

    /// Set choice `index` of a dropdown of `kind`.
    fn run_dropdown(&mut self, kind: DropdownKind, index: usize) {
        match kind {
            DropdownKind::Approval => {
                if let Some(&level) = APPROVAL_ROWS.get(index) {
                    self.request_approval(level);
                }
            }
            DropdownKind::FileMatch => self.open_file_choice(index),
        }
    }

    /// The approval levels, the agent's current one marked.
    fn approval_dropdown(&self) -> Dropdown {
        Dropdown::of(&APPROVAL_ROWS, self.hud.approval.as_ref(), |level| {
            approval_label(*level).to_string()
        })
    }

    /// Note where the footer drew the approval button this frame, its
    /// label and a column either side; `None` when it drew none.
    pub(crate) fn set_approval_button_area(&mut self, area: Option<Rect>) {
        self.areas.approval_button = area;
    }

    /// Whether the pointer is on the approval button, as last drawn.
    pub(in crate::app) fn on_approval_button(&self, column: u16, row: u16) -> bool {
        contains(self.areas.approval_button, column, row)
    }

    /// Whether the approval button is lit: under the pointer, or while
    /// its dropdown is open.
    #[must_use]
    pub(crate) fn approval_button_lit(&self) -> bool {
        self.hover() == Some(HoverTarget::ApprovalButton)
            || self
                .context_menu
                .as_ref()
                .is_some_and(|menu| menu.target == MenuTarget::Dropdown(DropdownKind::Approval))
    }

    /// A left press on the approval button opens its dropdown. Returns
    /// whether the press was on it.
    pub(in crate::app) fn click_approval_button(&mut self, mouse: MouseEvent) -> bool {
        if mouse.kind != MouseEventKind::Down(MouseButton::Left)
            || !self.on_approval_button(mouse.column, mouse.row)
            || !matches!(self.state(), AppState::Idle | AppState::Processing)
        {
            return false;
        }
        let Some(button) = self.areas.approval_button else {
            return false;
        };
        let dropdown = self.approval_dropdown();
        self.open_dropdown(DropdownKind::Approval, button, dropdown);
        true
    }
}

#[cfg(test)]
mod tests;
