//! The open dialog that makes or changes something (`form_modal`): a
//! new channel, project, permanent agent, workflow or vault secret, or a
//! channel being edited.
//!
//! ```text
//! ┌ NEW WORKFLOW ──────────────────────────┐
//! │                                        │
//! │  › Name                                │
//! │      nightly█                          │
//! │                                        │
//! │                    Cancel   Create     │
//! │                                        │
//! └────────────────────────────────────────┘
//! ```
//!
//! The ratatui [`Modal`] draws the backdrop, the border, the title and the
//! status line (a notification on screen). The body is zui's kit modal
//! (`zui::kit::Modal::body`), laid out and painted into its cells as
//! every zui form is (`super::super::zui_form`). Where each text field's
//! text went is recorded for the pointer, and the laid-out body for the
//! modal's presses.

use super::super::zui_form::{body_rows, field_cells, lay_out, paint_body, text_room};
use super::with_notice;
use crate::app::FieldId;
use crate::components::{Modal, ModalArea};
use crate::{App, Theme};
use aura_ui_widgets::zui_look;
use ratatui::text::Line;
use ratatui::Frame;
use std::time::Instant;
use zui::kit::{ModalProps, ModalState};
use zui::ViewCx;

/// Draw the dialog, if one is open.
pub(super) fn render(frame: &mut Frame, app: &mut App, theme: &Theme) -> Option<ModalArea> {
    let title = app.open_form()?.kind.form().title();
    let screen = frame.area();
    let modal = with_notice(Modal::new(title, theme), app, theme);
    let width = modal.body_width(screen);
    let look = zui_look::theme(theme);
    let state = app.form_modal_state()?.clone();
    let whole = app.form_view(None)?;
    let room = text_room(&whole.props, &body(&whole.props, &state, &look, width));
    let view = app.form_view(Some(room.unwrap_or(width)))?;
    let laid = body(&view.props, &state, &look, width);
    let rows = body_rows(&view.props, &laid);
    let area = modal.render(frame.buffer_mut(), screen, &vec![Line::default(); rows]);
    paint_body(frame.buffer_mut(), area.body, &laid, theme);
    for &(field, start) in &view.starts {
        let at = (field, start, FieldId::Form(field));
        if let Some(cells) = field_cells(&view.props, &laid, at, area.body) {
            app.record_text_field(cells);
        }
    }
    app.set_form_drawn(laid, (area.body.x, area.body.y));
    Some(area)
}

/// The modal's body of `props` laid out `width` cells wide, from (0, 0).
fn body(props: &ModalProps, state: &ModalState, look: &zui::Theme, width: usize) -> zui::Frame {
    let node = zui::kit::Modal::body(props, state, &ViewCx::new(Instant::now(), look));
    lay_out(&node, look, width, 0)
}
