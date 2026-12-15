//! The pointer on a code block of the chat the window draws, whose lines
//! are longer than its box (`chat/code/scroll.rs`): a sideways turn of
//! the wheel or swipe of the touchpad, or the wheel with Shift held,
//! scrolls the block's lines sideways, and a drag of its thumb moves
//! them as far as the thumb goes. A mostly upright swipe scrolls the
//! chat as anywhere else, and a block that fits takes no wheel at all.

use super::super::Shell;
use crate::chat::hits::ChatHit;
use crate::geom::Point;
use winit::event::MouseScrollDelta;

/// Columns one notch of the wheel scrolls a code block sideways.
const NOTCH_COLUMNS: f32 = 6.0;

/// A press on a code block's thumb, being dragged.
#[derive(Debug, Clone, Copy)]
pub(super) struct CodeDrag {
    block: u64,
    element: usize,
    /// Where across the window it was pressed
    from_x: f32,
    /// How far the block was scrolled then
    from_scroll: f32,
}

impl Shell {
    /// The wheel turned by `delta` over the chat: when it turned sideways
    /// (or upright with Shift held) over a code block that scrolls, the
    /// block's lines move. Returns whether it took the turn.
    pub(super) fn wheel_code(&mut self, delta: MouseScrollDelta) -> bool {
        let Some(in_grid) = self.pointer.on_grid.filter(|at| self.over_chat(*at)) else {
            return false;
        };
        let shift = self.modifiers.shift_key();
        let Some(by) = sideways(delta, shift, self.metrics.cell.width) else {
            return false;
        };
        let at = self.chat_point(in_grid);
        let Some(target) = self.painter.chat().code_at(at) else {
            return false;
        };
        self.dirty |= self
            .painter
            .chat_mut()
            .scroll_code(&target, target.scroll + by);
        true
    }

    /// A left press at `in_grid` on the chat: on a code block's thumb it
    /// starts dragging it. Returns whether it did.
    pub(super) fn press_code_thumb(&mut self, in_grid: Point) -> bool {
        let Some(ChatHit::CodeThumb { block, element }) = self.chat_hit(in_grid) else {
            return false;
        };
        let Some(target) = self.painter.chat().code_of(block, element) else {
            return false;
        };
        self.pointer.code_drag = Some(CodeDrag {
            block,
            element,
            from_x: in_grid.x,
            from_scroll: target.scroll,
        });
        self.dirty = true;
        true
    }

    /// The pointer dragged to `in_grid` with the button down: when it is
    /// dragging a code block's thumb, the block's lines follow. Returns
    /// whether it is.
    pub(super) fn drag_code_thumb(&mut self, in_grid: Point) -> bool {
        let Some(drag) = self.pointer.code_drag else {
            return false;
        };
        let chat = self.painter.chat();
        if let Some(target) = chat.code_of(drag.block, drag.element) {
            let to = target.dragged(drag.from_scroll, in_grid.x - drag.from_x);
            self.dirty |= self.painter.chat_mut().scroll_code(&target, to);
        }
        true
    }

    /// The code block control lit: the thumb being dragged, else the copy
    /// button or thumb under the pointer, by its block and element.
    pub(in crate::shell) fn chat_code_hover(&self) -> Option<crate::chat::code::CodeHover> {
        use crate::chat::code::CodeControl;
        if let Some(drag) = self.pointer.code_drag {
            return Some((drag.block, drag.element, CodeControl::Thumb));
        }
        match self.pointer.chat_hover? {
            ChatHit::Copy { block, element } => Some((block, element, CodeControl::Copy)),
            ChatHit::CodeThumb { block, element } => Some((block, element, CodeControl::Thumb)),
            _ => None,
        }
    }
}

/// Pixels a turn `delta` of the wheel scrolls a code block's lines
/// sideways, columns `cell` pixels wide, when it turned sideways, or
/// upright with `shift` held; `None` for a turn that scrolls the chat.
/// The wheel turned toward the start of the lines (left, or up) gives
/// less than 0.
#[allow(clippy::cast_possible_truncation)]
pub(super) fn sideways(delta: MouseScrollDelta, shift: bool, cell: f32) -> Option<f32> {
    let (x, y) = match delta {
        MouseScrollDelta::LineDelta(x, y) => (x * NOTCH_COLUMNS * cell, y * NOTCH_COLUMNS * cell),
        MouseScrollDelta::PixelDelta(by) => (by.x as f32, by.y as f32),
    };
    let by = if shift && x == 0.0 {
        y
    } else if x.abs() > y.abs() {
        x
    } else {
        return None;
    };
    // The wheel's deltas move the content: to the right shows its start.
    (by.is_finite() && by != 0.0).then_some(-by)
}
