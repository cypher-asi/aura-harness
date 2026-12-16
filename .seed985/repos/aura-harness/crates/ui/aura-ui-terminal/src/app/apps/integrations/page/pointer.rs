//! The pointer on an integration's page. A press on a text field's text
//! is the field's (`line_field::pointer`), which takes it first. Any
//! other event inside the page's body is the form panel's, at the bounds
//! it was laid out at last frame: a press on a row focuses it (and runs
//! an action row), a click on a button cancels or saves, and the pointer
//! over a button lights it.

use crate::app::{contains, App};
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use zui::{Event, Point};

impl App {
    /// A pointer event while an integration's page is on screen. Returns
    /// whether it took the event: anything inside the page's body, unless
    /// a menu is open, which takes or closes on it.
    pub(in crate::app) fn integration_page_mouse(&mut self, mouse: MouseEvent) -> bool {
        if !self.integration_draws_center() || self.context_menu.is_some() {
            return false;
        }
        let area = self.integrations.page.as_ref().and_then(|page| page.area);
        if !contains(area, mouse.column, mouse.row) {
            if let Some(page) = self.integrations.page.as_mut() {
                // Off the page its buttons are no longer under the pointer.
                page.form.feed(Some(Event::PointerLeave));
            }
            return false;
        }
        self.hover = None;
        let wheel = match mouse.kind {
            MouseEventKind::ScrollDown => Some(true),
            MouseEventKind::ScrollUp => Some(false),
            _ => None,
        };
        if let Some(down) = wheel {
            self.wheel_integration_page(down);
            return true;
        }
        let Some(event) = self.page_event(mouse) else {
            return true;
        };
        let outcome = self.integrations.page.as_mut().and_then(|page| {
            let message = page.form.feed(Some(event))?;
            Some(page.form.message(message))
        });
        if let Some(outcome) = outcome {
            self.integration_page_outcome(outcome);
        }
        self.request_redraw();
        true
    }

    /// The wheel over the page scrolls it a row; the renderer keeps it
    /// within what there is to show.
    fn wheel_integration_page(&mut self, down: bool) {
        if let Some(page) = self.integrations.page.as_mut() {
            page.scroll = if down {
                page.scroll.saturating_add(1)
            } else {
                page.scroll.saturating_sub(1)
            };
        }
        self.request_redraw();
    }

    /// `mouse` as the form panel takes it, at its laid-out origin.
    fn page_event(&self, mouse: MouseEvent) -> Option<Event> {
        let page = self.integrations.page.as_ref()?;
        let (x, y) = page.form.drawn.as_ref()?.origin;
        // The middle of the cell, so a cell on a box's edge is inside it.
        let at = Point::new(
            f32::from(mouse.column) - f32::from(x) + 0.5,
            f32::from(mouse.row) - f32::from(y) + 0.5,
        );
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => Some(Event::press(at)),
            MouseEventKind::Up(MouseButton::Left) => Some(Event::release(at)),
            MouseEventKind::Moved | MouseEventKind::Drag(MouseButton::Left) => {
                Some(Event::PointerMove(at))
            }
            _ => None,
        }
    }
}
