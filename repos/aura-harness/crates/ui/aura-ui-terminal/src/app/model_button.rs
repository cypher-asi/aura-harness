//! The footer's model button: the model's name in the status line under
//! the input (`Opus 5.5`), its label and a column either side, lit with
//! the button hover under the pointer. A left press opens the model
//! picker for the chat on screen, as `/model` does, and a pick there sets
//! the model as it always has; the label follows once the kernel reports
//! it. The renderer draws it (`renderer/hud/buttons.rs`) and records
//! where.
//!
//! The approval level beside it is the footer's other button
//! (`dropdown.rs`); [`App::footer_button_at`] and
//! [`App::click_footer_button`] take the pointer for both.

use super::{contains, App, AppState, HoverTarget};
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

impl App {
    /// Note where the footer drew the model button this frame, its label
    /// and a column either side; `None` when it drew none.
    pub(crate) fn set_model_button_area(&mut self, area: Option<Rect>) {
        self.areas.model_button = area;
    }

    /// Whether the pointer is on the model button: the renderer lights
    /// it and a front end that sets its cursor shows a hand.
    #[must_use]
    pub fn hovers_model_button(&self) -> bool {
        self.hover() == Some(HoverTarget::ModelButton)
    }

    /// The footer button at a cell, the approval level's or the model's.
    pub(in crate::app) fn footer_button_at(&self, column: u16, row: u16) -> Option<HoverTarget> {
        if self.on_approval_button(column, row) {
            Some(HoverTarget::ApprovalButton)
        } else if contains(self.areas.model_button, column, row) {
            Some(HoverTarget::ModelButton)
        } else {
            None
        }
    }

    /// A left press on a footer button: the approval level opens its
    /// dropdown, the model the model picker. Returns whether the press
    /// was on one.
    pub(in crate::app) fn click_footer_button(&mut self, mouse: MouseEvent) -> bool {
        self.click_approval_button(mouse) || self.click_model_button(mouse)
    }

    /// A left press on the model button opens the model picker. Returns
    /// whether the press was on it.
    fn click_model_button(&mut self, mouse: MouseEvent) -> bool {
        if mouse.kind != MouseEventKind::Down(MouseButton::Left)
            || !contains(self.areas.model_button, mouse.column, mouse.row)
            || !matches!(self.state(), AppState::Idle | AppState::Processing)
        {
            return false;
        }
        self.hover = None;
        self.open_model_selector();
        true
    }
}
