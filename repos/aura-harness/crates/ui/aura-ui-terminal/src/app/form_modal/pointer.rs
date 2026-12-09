//! The pointer on an open dialog. A press on a text field's text is the
//! field's (`line_field::pointer`), which focuses it and selects in it.
//! Any other event inside the box is the modal's: a press on a row
//! focuses it, a click on a button cancels or confirms, and the pointer
//! over a button lights it.

use crate::app::App;
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use zui::{Event, Point};

impl App {
    /// A pointer event while a dialog is open: on a field's text, or
    /// anywhere inside its box. Returns whether it took the event; a
    /// press off the box is left to close it.
    pub(in crate::app) fn form_dialog_mouse(&mut self, mouse: MouseEvent) -> bool {
        if self.text_field_mouse(mouse) {
            return true;
        }
        let frame = self.modal_frame();
        if !crate::app::contains(frame, mouse.column, mouse.row) {
            return false;
        }
        self.form_mouse(mouse);
        true
    }

    /// A pointer event inside the dialog's box, off its fields' text.
    pub(in crate::app) fn form_mouse(&mut self, mouse: MouseEvent) {
        let origin = self
            .form
            .as_ref()
            .and_then(|open| open.drawn.as_ref())
            .map(|drawn| drawn.origin);
        let Some((x, y)) = origin else {
            return;
        };
        // The middle of the cell, so a cell on a box's edge is inside it.
        let at = Point::new(
            f32::from(mouse.column) - f32::from(x) + 0.5,
            f32::from(mouse.row) - f32::from(y) + 0.5,
        );
        let event = match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => Event::press(at),
            MouseEventKind::Up(MouseButton::Left) => Event::release(at),
            MouseEventKind::Moved | MouseEventKind::Drag(MouseButton::Left) => {
                Event::PointerMove(at)
            }
            _ => return,
        };
        let outcome = self.form.as_mut().and_then(|open| {
            let message = open.feed(Some(event))?;
            // A choice can also have a browse action: clicking its row opens
            // the same picker as Enter, while Left/Right still cycles it.
            if let (
                MouseEventKind::Down(MouseButton::Left),
                zui::kit::ModalMessage::Focused(zui::kit::ModalFocus::Field(field)),
            ) = (mouse.kind, &message)
            {
                if let Some(action) = open.kind.form().action(*field) {
                    return Some(super::FormOutcome::Run(action));
                }
            }
            Some(open.message(message))
        });
        if let Some(outcome) = outcome {
            self.form_outcome(outcome);
        }
        self.ticks.redraw = true;
    }
}
