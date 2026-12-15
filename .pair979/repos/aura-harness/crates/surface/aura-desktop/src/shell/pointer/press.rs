//! Presses on the tab bar and on the panels' chrome.

use super::super::{Effect, Shell};
use super::DOUBLE_CLICK;
use crate::chrome;
use crate::tab_bar::Hit;
use aura_ui_terminal::{Pane, PaneTab};
use std::time::Instant;
use winit::event::MouseButton;

impl Shell {
    /// A button went down on the tab bar: left picks a tab and starts
    /// dragging it along the bar, opens or closes the overview, opens a
    /// tab, hides or shows the right
    /// column, minimizes or maximizes the window or opens the power menu,
    /// middle closes the tab under the pointer, and left on empty space
    /// moves the window, or maximizes it when pressed twice.
    pub(super) fn bar_press(&mut self, button: MouseButton, now: Instant) {
        // What these open isn't drawn in the phone view.
        let opens = matches!(
            self.bar.hover(),
            Some(Hit::Overview | Hit::New | Hit::SideToggle | Hit::Power)
        );
        if self.phone.shown && opens {
            return;
        }
        match (self.bar.hover(), button) {
            (Some(Hit::Tab(index)), MouseButton::Left) => {
                self.tabs.focus(index);
                // By id: the `settle` after this press may close tabs.
                self.pointer.tab_drag = self.tabs.id_at(index);
            }
            (Some(Hit::Tab(index)), MouseButton::Middle) => {
                self.tabs.close(index);
            }
            (Some(Hit::Overview), MouseButton::Left) => self.toggle_overview(now),
            (Some(Hit::New), MouseButton::Left) => {
                // The folder is asked for in the desktop, not behind the
                // overview.
                self.close_overview(now);
                self.tabs.new_tab();
            }
            (Some(Hit::SideToggle), MouseButton::Left) => {
                self.tabs.front_mut().tui.toggle_side_column();
            }
            (Some(Hit::Minimize), MouseButton::Left) => self.effects.push(Effect::Minimize),
            (Some(Hit::Maximize), MouseButton::Left) => self.effects.push(Effect::ToggleMaximize),
            (Some(Hit::Power), MouseButton::Left) => self.tabs.front_mut().tui.open_power_menu(),
            (None, MouseButton::Left) => {
                let double = self
                    .pointer
                    .last_bar_press
                    .is_some_and(|at| now.saturating_duration_since(at) < DOUBLE_CLICK);
                self.pointer.last_bar_press = (!double).then_some(now);
                self.effects.push(if double {
                    Effect::ToggleMaximize
                } else {
                    Effect::Drag
                });
            }
            _ => {}
        }
    }

    /// A button went down on a panel's title bar or a divider: left picks
    /// the tab, closes what covers the panel, expands or restores it,
    /// switches its lists between the agent's and the project's, opens the
    /// agent's plan, clears the text selection, or starts dragging the
    /// divider. Right on the chat's bar opens the menu of the agent whose
    /// chat it heads.
    pub(super) fn chrome_press(&mut self, hit: chrome::Hit, button: MouseButton) {
        if button == MouseButton::Right {
            self.chrome_right_press(hit);
            return;
        }
        if button != MouseButton::Left {
            return;
        }
        let tui = &mut self.tabs.front_mut().tui;
        match hit {
            chrome::Hit::Tab(tab) => tui.select_pane_tab(tab),
            chrome::Hit::Close(pane) => tui.close_pane_view(pane),
            chrome::Hit::Expand(pane) => tui.expand_pane(pane),
            chrome::Hit::Scope(pane) => tui.toggle_pane_scope(pane),
            chrome::Hit::Plan(pane) => tui.open_pane_plan(pane),
            chrome::Hit::Bar(_) => tui.clear_selection(),
            chrome::Hit::Divider(divider) => {
                let at = self.pointer.on_grid.unwrap_or_default();
                self.pointer.dragging = Some(super::divider::DividerDrag::start(divider, at));
            }
        }
    }

    /// A right press on the chat panel's bar, its tabs included: the menu
    /// of the agent whose chat the bar heads, where the pointer is.
    fn chrome_right_press(&mut self, hit: chrome::Hit) {
        let on_chat_bar = matches!(
            hit,
            chrome::Hit::Bar(Pane::Chat) | chrome::Hit::Tab(PaneTab::Chat(_))
        );
        let Some(at) = self.pointer.on_grid.filter(|_| on_chat_bar) else {
            return;
        };
        let cell = self.cell_at(at);
        let tui = &mut self.tabs.front_mut().tui;
        self.dirty |= tui.open_chat_bar_menu(cell.x, cell.y);
    }
}
