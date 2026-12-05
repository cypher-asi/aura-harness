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
//! status line (a notification on screen). The body is zui-kit's modal
//! (`zui_kit::Modal::body`), laid out a cell a unit at the body's width
//! and painted into its cells by the cell painter
//! (`aura_ui_widgets::zui_look::cells`). Where each text field's text
//! went is recorded for the pointer, and the laid-out body for the
//! modal's presses.

use super::with_notice;
use crate::app::{FieldCells, FieldId};
use crate::components::{Modal, ModalArea};
use crate::{App, Theme};
use aura_ui_widgets::zui_look::{self, cells, TermColors};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect as Area;
use ratatui::text::Line;
use ratatui::Frame;
use std::time::Instant;
use zui::layout::MonoMeasure;
use zui::{Rect, ViewCx};
use zui_kit::{ModalProps, ModalState};

/// Rows the body is laid out in: more than any screen shows.
const LAYOUT_ROWS: f32 = 1000.0;

/// Draw the dialog, if one is open.
pub(super) fn render(frame: &mut Frame, app: &mut App, theme: &Theme) -> Option<ModalArea> {
    let title = app.open_form()?.kind.form().title();
    let screen = frame.area();
    let modal = with_notice(Modal::new(title, theme), app, theme);
    let width = modal.body_width(screen);
    let look = zui_look::theme(theme);
    let state = app.form_modal_state()?.clone();
    let whole = app.form_view(None)?;
    let room = text_room(&whole.props, &lay_out(&whole.props, &state, &look, width));
    let view = app.form_view(Some(room.unwrap_or(width)))?;
    let laid = lay_out(&view.props, &state, &look, width);
    let rows = body_rows(&view.props, &laid);
    let area = modal.render(frame.buffer_mut(), screen, vec![Line::default(); rows]);
    paint_body(frame.buffer_mut(), area.body, &laid, theme);
    for &(field, start) in &view.starts {
        if let Some(cells) = field_cells(&view.props, &laid, (field, start), area.body) {
            app.record_text_field(cells);
        }
    }
    app.set_form_drawn(laid, (area.body.x, area.body.y));
    Some(area)
}

/// The body of `props` laid out `width` cells wide, from (0, 0).
fn lay_out(props: &ModalProps, state: &ModalState, look: &zui::Theme, width: usize) -> zui::Frame {
    let body = zui_kit::Modal::body(props, state, &ViewCx::new(Instant::now(), look));
    let width = f32::from(u16::try_from(width).unwrap_or(u16::MAX));
    let area = Rect::new(0.0, 0.0, width, LAYOUT_ROWS);
    zui::render(&body, look, area, &MonoMeasure::CELLS)
}

/// Rows the body takes: down to the bottom of its buttons.
fn body_rows(props: &ModalProps, laid: &zui::Frame) -> usize {
    usize::from(cells(laid.bounds(&props.buttons_key()).bottom()))
}

/// The columns a text field's text has: its value row's, less its indent
/// each side. `None` without a text field.
fn text_room(props: &ModalProps, laid: &zui::Frame) -> Option<usize> {
    let field = props.fields.iter().position(|field| field.kind.is_text())?;
    let (row, text) = (
        laid.bounds(&props.value_key(field)),
        laid.bounds(&props.text_key(field)),
    );
    let indent = text.x - row.x;
    Some(usize::from(cells(row.w - 2.0 * indent)).max(1))
}

/// Where field `field`'s text went on screen, the body at `body`, its
/// shown text starting at byte `start`; `None` for a disabled field or
/// one cut off the bottom.
fn field_cells(
    props: &ModalProps,
    laid: &zui::Frame,
    (field, start): (usize, usize),
    body: Area,
) -> Option<FieldCells> {
    if !props.focusable(field) {
        return None;
    }
    let row = laid.bounds(&props.value_key(field));
    let text = laid.bounds(&props.text_key(field));
    let y = body.y.checked_add(cells(text.y))?;
    if y >= body.bottom() {
        return None;
    }
    Some(FieldCells {
        id: FieldId::Form(field),
        x: body.x.saturating_add(cells(text.x)),
        y,
        room: cells(row.w - 2.0 * (text.x - row.x)).max(1),
        start,
    })
}

/// Paint `laid` into the `body` cells of `buf`, over what the frame drew
/// there.
fn paint_body(buf: &mut Buffer, body: Area, laid: &zui::Frame, theme: &Theme) {
    let mut cut = Buffer::empty(body);
    copy_cells(buf, &mut cut, body);
    cells::paint(&laid.list, &mut cut, &TermColors::of(theme));
    copy_cells(&cut, buf, body);
}

/// Copy the cells of `area` from `from` to `to`.
fn copy_cells(from: &Buffer, to: &mut Buffer, area: Area) {
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            if let (Some(cell), Some(into)) = (from.cell((x, y)), to.cell_mut((x, y))) {
                *into = cell.clone();
            }
        }
    }
}

/// A zui length as whole cells.
fn cells(length: f32) -> u16 {
    let clamped = length.round().clamp(0.0, f32::from(u16::MAX));
    // In 0..=u16::MAX after the clamp, so the cast keeps the value.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cells = clamped as u16;
    cells
}
