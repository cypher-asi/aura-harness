//! What the painter lays over the code blocks and row copy buttons on
//! screen each frame, over their kept quads: the copy button and the
//! scroll bar thumb under the pointer (or the thumb being dragged), lit
//! as the style guide's hover state, and the copy buttons that just
//! copied, which show Carbon's check mark in the accent.

use super::super::block::Pen;
use super::super::hits::SpotKind;
use super::super::kept::Kept;
use super::scroll::{thumb_pill, THUMB_RADIUS};
use crate::geom::{Point, Rectangle, Size};
use crate::scene::Layers;
use crate::zui_paint;
use aura_ui::icon::Icon;
use aura_ui_terminal::view::chat::RowCopied;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::text::Line;
use rustc_hash::FxHashMap;

/// Pixels the hover fill reaches past a code block's copy icon on each
/// side.
const HOVER_PAD: f32 = 3.0;
/// The hover fill's corners: `radius` in the style guide.
const HOVER_RADIUS: u8 = 3;

/// The part of a code block the pointer is on, or drags, which the chat
/// lights.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeControl {
    /// Its copy button
    Copy,
    /// Its scroll bar's thumb
    Thumb,
}

/// The code block control lit, by its block and element.
pub type CodeHover = (u64, usize, CodeControl);

/// The copy buttons that just copied, when any did: a code block's (its
/// block and element) and one in a block's rows; and the code block
/// control under the pointer.
pub(in crate::chat) type Copied<'a> = (
    Option<(u64, usize)>,
    Option<&'a RowCopied>,
    Option<CodeHover>,
);

/// Mark the code block control under the pointer and the copy buttons
/// that just copied, those on screen: see [`copied_spot`],
/// [`paint_copied`] and [`paint_copied_row`].
pub(in crate::chat) fn mark_copied(
    (code, row, hovered): Copied<'_>,
    (blocks, placed): (&FxHashMap<u64, Kept>, &[(u64, f32)]),
    pen: &mut Pen<'_>,
    out: &mut Layers,
) {
    let lit_copy = mark_hovered(hovered, (blocks, placed), pen, out);
    if let Some(rect) = copied_spot(code, blocks, placed) {
        let cover = if lit_copy == code {
            pen.colors.card
        } else {
            pen.colors.surface
        };
        paint_copied(pen, (rect, cover), out);
    }
    let Some(row) = row else {
        return;
    };
    let at = |kind: &SpotKind| matches!(kind, SpotKind::RowCopy { index } if *index == row.index);
    if let Some(rect) = spot_of(row.block, blocks, placed, at) {
        paint_copied_row(pen, rect, &row.button, out);
    }
}

/// Light the code block control `hovered`, when it is on screen: a copy
/// button gets the hover fill with its icon in the strongest text color,
/// a thumb turns the accent. Returns the copy button it lit, by its
/// block and element.
fn mark_hovered(
    hovered: Option<CodeHover>,
    (blocks, placed): (&FxHashMap<u64, Kept>, &[(u64, f32)]),
    pen: &mut Pen<'_>,
    out: &mut Layers,
) -> Option<(u64, usize)> {
    let (block, element, control) = hovered?;
    let want = |kind: &SpotKind| match control {
        CodeControl::Copy => matches!(kind, SpotKind::Copy { element: at } if *at == element),
        CodeControl::Thumb => {
            matches!(kind, SpotKind::CodeThumb { element: at } if *at == element)
        }
    };
    let rect = spot_of(block, blocks, placed, want)?;
    let colors = pen.colors;
    if control == CodeControl::Thumb {
        out.under.extend(zui_paint::rgba_quad(
            thumb_pill(rect),
            colors.accent,
            THUMB_RADIUS,
        ));
        return None;
    }
    let [x0, y0, x1, y1] = rect;
    let fill = [
        x0 - HOVER_PAD,
        y0 - HOVER_PAD,
        x1 + HOVER_PAD,
        y1 + HOVER_PAD,
    ];
    out.under
        .extend(zui_paint::rgba_quad(fill, colors.card, HOVER_RADIUS));
    copy_icon(pen, (rect, Icon::Copy, colors.fg), out);
    Some((block, element))
}

/// Where the copy button of the code block that just copied (`copied`:
/// its block and element) is on screen, as kept in `blocks` and placed
/// at `placed`: left, top, right and bottom in the window.
fn copied_spot(
    copied: Option<(u64, usize)>,
    blocks: &FxHashMap<u64, Kept>,
    placed: &[(u64, f32)],
) -> Option<[f32; 4]> {
    let (block, element) = copied?;
    let at = |kind: &SpotKind| matches!(kind, SpotKind::Copy { element: at } if *at == element);
    spot_of(block, blocks, placed, at)
}

/// Where the spot of block `block` that is `want` is on screen.
fn spot_of(
    block: u64,
    blocks: &FxHashMap<u64, Kept>,
    placed: &[(u64, f32)],
    want: impl Fn(&SpotKind) -> bool,
) -> Option<[f32; 4]> {
    let top = placed.iter().find(|(id, _)| *id == block)?.1;
    let spot = (blocks.get(&block)?.painted.spots.iter()).find(|spot| want(&spot.kind))?;
    let [x0, y0, x1, y1] = spot.rect;
    Some([x0, top + y0, x1, top + y1])
}

/// Over the copy button that just copied, at `rect`: `cover`, the code
/// box's shade or the hover fill, over its icon, then Carbon's check mark
/// in the accent, as the grid's `CopyButton` shows it copied, until
/// `design::COPIED_FLASH` passes.
fn paint_copied(pen: &mut Pen<'_>, (rect, cover): ([f32; 4], [u8; 4]), out: &mut Layers) {
    out.over.extend(zui_paint::rgba_quad(rect, cover, 0));
    copy_icon(pen, (rect, Icon::Checkmark, pen.colors.accent), out);
}

/// `icon` in `color` in the copy button's square `rect`.
fn copy_icon(pen: &mut Pen<'_>, (rect, icon, color): ([f32; 4], Icon, [u8; 4]), out: &mut Layers) {
    let [x0, y0, x1, y1] = rect;
    let at = Point::new(x0, y0);
    let size =
        crate::shapes::icon::cell_size(Rectangle::new(at, Size::new(pen.space.cell_w, y1 - y0)));
    zui_paint::icon(
        (&mut *pen.text, &mut out.over),
        icon,
        (Rectangle::new(at, Size::new(x1 - x0, y1 - y0)), size),
        color,
    );
}

/// Over a row's copy button that just copied, at `rect`: the chat's
/// background over the button at rest, then `button`, the grid's button
/// copied, in the same cells.
fn paint_copied_row(pen: &mut Pen<'_>, rect: [f32; 4], button: &Line<'_>, out: &mut Layers) {
    let [x0, y0, x1, y1] = rect;
    let background = crate::geom::rgba(pen.palette.bg);
    out.over
        .extend(zui_paint::rgba_quad([x0, y0, x1, y1], background, 0));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cells = ((x1 - x0) / pen.space.cell_w)
        .round()
        .clamp(1.0, f32::from(u16::MAX)) as u16;
    let mut buffer = Buffer::empty(Rect::new(0, 0, cells, 1));
    aura_ui_terminal::zui_look::cell_lines::paragraph(
        &mut buffer,
        Rect::new(0, 0, cells, 1),
        button.clone(),
        (0, false),
    );
    let mut mark = Layers::default();
    let style = (pen.metrics, pen.palette);
    crate::paint::paint_cells(pen.text, style, x0, &mut buffer, &mut mark);
    #[allow(clippy::cast_possible_truncation)]
    out.extend_lowered(&mark, y0.round() as i32);
}
