//! The plan bar under the Chat body: the plan the agent on screen works
//! to, on one shared row above the to-do drawer, the benchmark panel and
//! the queued messages, whether or not any of those show.
//!
//! The bar shows while the agent on screen has a plan with a name
//! ([`App::active_plan`]); it does not depend on the to-dos or the queue.
//! A left press on it opens the plan over the chat. A pointer move over
//! it lights it and is never used up, so the rest of the screen still
//! sees where the pointer went.
//!
//! The chat's title bar, where the front end draws it, has a PLAN button
//! for the same plan ([`App::header_plan`]), named or not. The bar's end,
//! the button and the info beside it, waits for the plan of an agent put
//! on screen and fades in once it comes (see `reveal`).

mod reveal;

use super::App;
use crate::events::PlanView;
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::layout::Rect;

/// Where the plan bar was drawn, and whether the pointer is on it.
#[derive(Debug, Default)]
pub(crate) struct PlanBar {
    /// The bar's rows in the last frame, with the plan's path
    row: Option<(Rect, String)>,
    /// Whether the pointer is on the bar
    hovered: bool,
    /// When the chat bar's end, beside its PLAN button, shows
    reveal: reveal::PlanReveal,
}

impl App {
    /// The plan the bar shows: the active plan, when an agent is on
    /// screen and the plan has a name.
    #[must_use]
    pub(crate) fn plan_bar_plan(&self) -> Option<&PlanView> {
        if self.no_agent_on_screen() {
            return None;
        }
        self.active_plan()
            .filter(|plan| !plan.name.trim().is_empty())
    }

    /// The path of the plan the chat bar's PLAN button opens: the active
    /// plan's, when an agent is on screen, named or not.
    #[must_use]
    pub(crate) fn header_plan(&self) -> Option<&str> {
        if self.no_agent_on_screen() {
            return None;
        }
        self.active_plan()
            .map(|plan| plan.path.as_str())
            .filter(|path| !path.trim().is_empty())
    }

    /// Open the plan of [`Self::header_plan`] over the chat, as the PLAN
    /// button does; nothing without one.
    pub(crate) fn open_agent_plan(&mut self) {
        let Some(path) = self.header_plan().map(str::to_string) else {
            return;
        };
        self.clear_selection();
        self.open_plan_at(&path, None);
    }

    /// Record where the bar went this frame, with the plan's path; `None`
    /// when it was not drawn, which also ends a hover over it.
    pub(crate) fn set_plan_bar_row(&mut self, row: Option<(Rect, String)>) {
        if row.is_none() {
            self.plan_bar.hovered = false;
        }
        self.plan_bar.row = row;
    }

    /// Whether the pointer is on the bar.
    #[must_use]
    pub(crate) const fn plan_bar_hovered(&self) -> bool {
        self.plan_bar.hovered
    }

    /// Pointer state that changes how the bar looks, so a move that
    /// leaves it as it was skips a redraw.
    pub(super) const fn plan_bar_pointer_state(&self) -> bool {
        self.plan_bar.hovered
    }

    /// Forget the pointer over the bar, as when a modal opened over it.
    pub(super) fn drop_plan_bar_hover(&mut self) {
        self.plan_bar.hovered = false;
    }

    /// Take a mouse event aimed at the bar. Returns whether the bar used
    /// it: a left press on it, which opens the plan. A move or a release
    /// only lights it or puts it out.
    pub(super) fn plan_bar_mouse(&mut self, kind: MouseEventKind, column: u16, row: u16) -> bool {
        let area = self.plan_bar.row.as_ref().map(|(area, _)| *area);
        let on_bar = super::contains(area, column, row);
        match kind {
            MouseEventKind::Down(MouseButton::Left) if on_bar => {
                let Some((_, path)) = self.plan_bar.row.clone() else {
                    return false;
                };
                self.clear_selection();
                self.open_plan_at(&path, None);
                true
            }
            MouseEventKind::Moved | MouseEventKind::Up(_) => {
                self.plan_bar.hovered = on_bar;
                false
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests;
