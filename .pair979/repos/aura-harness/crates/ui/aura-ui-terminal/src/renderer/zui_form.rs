//! A zui form's body in the terminal's cells, for the dialog that makes
//! or changes something (`modals::form`, zui's kit `Modal`) and for an
//! integration's page (`integration_page`, zui's kit `FormPanel`).
//!
//! The body is laid out a cell a unit at its width, then painted into its
//! cells by the cell painter (`aura_ui_widgets::zui_look::cells`). Where
//! each text field's text went is recorded for the pointer, under the
//! [`FieldId`] the host names it by. A body taller than its room is laid
//! out from a row above its top, the rows above clipped away.

use crate::app::{FieldCells, FieldId};
use crate::Theme;
use aura_ui_widgets::zui_look::{cells, TermColors};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect as Area;
use zui::kit::ModalProps;
use zui::layout::MonoMeasure;
use zui::{Node, Rect};

/// Rows a body is laid out in: more than any screen shows.
const LAYOUT_ROWS: f32 = 1000.0;

/// `body` laid out `width` cells wide, its row `top` at the top.
pub(super) fn lay_out(body: &Node, look: &zui::Theme, width: usize, top: u16) -> zui::Frame {
    let width = f32::from(u16::try_from(width).unwrap_or(u16::MAX));
    let area = Rect::new(0.0, -f32::from(top), width, LAYOUT_ROWS);
    zui::render(body, look, area, &MonoMeasure::CELLS)
}

/// `body` laid out as [`lay_out`] does, each char as wide as the cells
/// a terminal gives it: two for CJK, none for a combining mark. zui's
/// own measure counts chars, which cuts a run holding wide chars short.
pub(super) fn lay_out_wide(body: &Node, look: &zui::Theme, width: usize) -> zui::Frame {
    let width = f32::from(u16::try_from(width).unwrap_or(u16::MAX));
    let area = Rect::new(0.0, 0.0, width, LAYOUT_ROWS);
    zui::render(body, look, area, &CellMeasure)
}

/// Terminal cells by the chars' display widths.
struct CellMeasure;

impl zui::layout::TextMeasure for CellMeasure {
    fn text(&self, text: &str, style: &zui::style::TextStyle) -> zui::Size {
        let cells = unicode_width::UnicodeWidthStr::width(text);
        let cells = u16::try_from(cells).unwrap_or(u16::MAX);
        zui::Size::new(f32::from(cells) * style.size, style.size * style.line)
    }
}

/// Rows the body takes: down to the bottom of its buttons.
pub(super) fn body_rows(props: &ModalProps, laid: &zui::Frame) -> usize {
    usize::from(cells(laid.bounds(&props.buttons_key()).bottom()))
}

/// The columns a text field's text has: its value row's, less its indent
/// each side. `None` without a text field.
pub(super) fn text_room(props: &ModalProps, laid: &zui::Frame) -> Option<usize> {
    let field = props.fields.iter().position(|field| field.kind.is_text())?;
    let (row, text) = (
        laid.bounds(&props.value_key(field)),
        laid.bounds(&props.text_key(field)),
    );
    let indent = text.x - row.x;
    Some(usize::from(cells(row.w - 2.0 * indent)).max(1))
}

/// Where field `field`'s text went on screen as `id`, the body at
/// `body`, its shown text starting at byte `start`; `None` for a disabled
/// field or one cut off the top or the bottom.
pub(super) fn field_cells(
    props: &ModalProps,
    laid: &zui::Frame,
    (field, start, id): (usize, usize, FieldId),
    body: Area,
) -> Option<FieldCells> {
    if !props.focusable(field) {
        return None;
    }
    let row = laid.bounds(&props.value_key(field));
    let text = laid.bounds(&props.text_key(field));
    if text.y < 0.0 {
        return None;
    }
    let y = body.y.checked_add(cells(text.y))?;
    if y >= body.bottom() {
        return None;
    }
    Some(FieldCells {
        id,
        x: body.x.saturating_add(cells(text.x)),
        y,
        room: cells(row.w - 2.0 * (text.x - row.x)).max(1),
        start,
    })
}

/// Paint `laid` into the `body` cells of `buf`, over what was drawn
/// there.
pub(super) fn paint_body(buf: &mut Buffer, body: Area, laid: &zui::Frame, theme: &Theme) {
    cells::paint_in(&laid.list, buf, body, &TermColors::of(theme));
}

/// A zui length as whole cells.
pub(super) fn cells(length: f32) -> u16 {
    let clamped = length.round().clamp(0.0, f32::from(u16::MAX));
    // In 0..=u16::MAX after the clamp, so the cast keeps the value.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cells = clamped as u16;
    cells
}
