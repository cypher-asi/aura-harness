//! Where the native chat's blocks go on screen as it scrolls.
//!
//! The App still scrolls the chat by its grid rows, so the wheel, page
//! keys, HISTORY jumps, following the end and the scrollbar keep one
//! source of truth (decision 14 of `docs/desktop-native-chat.md`). The
//! desktop lays a block out at its own height in pixels, so the top of
//! the body is put as far into the anchor block, the gap above it
//! included, as the grid's rows were into it: a block twice as tall in
//! pixels scrolls twice as many pixels per row. The glide's slide
//! between rows is scaled the same way, so a scroll moves without a jump
//! where the App takes its next row.
//!
//! Following the end, the chat keeps the grid's rule
//! (`renderer/chat_panel/rows.rs::end_padding`): the head, the latest
//! message the user sent (or the first block when none was), sits at the
//! top of the body and the reply streams in below it with the view
//! still. Once the end would reach the blank bottom quarter
//! ([`Scroll::room`]), the end sits on that room's top edge and the head
//! scrolls up off the top. Both put the end in the same place at the
//! crossover, so nothing jumps.
//!
//! Scrolled near the end, the blocks under the anchor may end higher
//! than following would put the end when they are shorter in pixels than
//! in rows; the chat then sits as if following, rather than show less
//! than the end.

use super::look::Spacing;
use aura_ui_terminal::view::chat::{BlockRole, ChatAnchor, ChatBlock, HostedChat};
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// Where the chat is scrolled to this frame, for placing its blocks.
#[derive(Debug, Clone, Copy)]
pub struct Scroll {
    /// The body's top and the bottom blocks may reach, in pixels
    pub top: f32,
    pub bottom: f32,
    /// Pixels kept blank above `bottom` while following the end
    pub room: f32,
    /// Pixels of a grid row the chat is drawn higher than its rows say,
    /// the glide's slide
    pub slide: f32,
}

impl Scroll {
    /// The lowest the conversation's end comes while following.
    fn limit(&self, space: Spacing) -> f32 {
        self.bottom - self.room.max(space.pad / 2.0)
    }
}

/// Blocks on screen with the top of each, in order.
type Placed = Vec<(u64, f32)>;

/// The blocks on screen and the top of each, in order. `height_of`
/// gives a block's painted height, painting it if it must.
pub fn place(
    view: &HostedChat,
    space: Spacing,
    scroll: Scroll,
    height_of: &mut dyn FnMut(&Arc<ChatBlock>) -> f32,
) -> Placed {
    let blocks = &view.doc.blocks;
    let anchor = view.anchor.filter(|_| !view.following).and_then(|anchor| {
        let first = blocks.iter().position(|b| b.id == anchor.block)?;
        Some((first, anchor))
    });
    let Some((first, anchor)) = anchor else {
        return follow(blocks, space, scroll, height_of).0;
    };
    let (placed, end) = from_anchor(blocks, space, scroll, (first, anchor), height_of);
    if end >= scroll.bottom {
        return placed;
    }
    // The blocks ran out on screen: the end blocks are measured already.
    let (following, follow_end) = follow(blocks, space, scroll, height_of);
    if end >= follow_end {
        placed
    } else {
        following
    }
}

/// The blocks from the anchor down, and where the last of them ends;
/// it stops at the first block that reaches the bottom.
fn from_anchor(
    blocks: &[Arc<ChatBlock>],
    space: Spacing,
    scroll: Scroll,
    (first, anchor): (usize, ChatAnchor),
    height_of: &mut dyn FnMut(&Arc<ChatBlock>) -> f32,
) -> (Placed, f32) {
    let gap = space.gap;
    let above = if first > 0 { gap } else { 0.0 };
    let unit = above + height_of(&blocks[first]);
    // Pixels per grid row of the anchor block, for the slide.
    #[allow(clippy::cast_precision_loss)]
    let scale = unit / (anchor.of.max(1) as f32 * space.cell_h);
    let mut y = scroll.top + space.pad / 2.0 - anchor.share() * unit - scroll.slide * scale;
    let mut placed = Vec::new();
    for (index, block) in blocks.iter().enumerate().skip(first) {
        if index > first || first > 0 {
            y += gap;
        }
        let height = height_of(block);
        placed.push((block.id, y));
        y += height;
        if y >= scroll.bottom {
            break;
        }
    }
    (placed, y)
}

/// The blocks as the chat follows its end, and where the end is: the
/// head at the top as a jump puts a block, unless the blocks from it
/// down pass the room line, when the end sits on that line.
fn follow(
    blocks: &[Arc<ChatBlock>],
    space: Spacing,
    scroll: Scroll,
    height_of: &mut dyn FnMut(&Arc<ChatBlock>) -> f32,
) -> (Placed, f32) {
    let limit = scroll.limit(space);
    let head = (blocks.iter())
        .rposition(|block| block.role == BlockRole::User)
        .unwrap_or(0);
    let mut y = scroll.top + space.pad / 2.0;
    let mut placed = Vec::new();
    for (index, block) in blocks.iter().enumerate().skip(head) {
        if index > 0 {
            y += space.gap;
        }
        placed.push((block.id, y));
        y += height_of(block);
        if y > limit {
            return (from_end(blocks, space, scroll.top, limit, height_of), limit);
        }
    }
    (placed, y)
}

/// The blocks up from the end, the last one ending on `end`.
fn from_end(
    blocks: &[Arc<ChatBlock>],
    space: Spacing,
    top: f32,
    end: f32,
    height_of: &mut dyn FnMut(&Arc<ChatBlock>) -> f32,
) -> Placed {
    let mut y = end;
    let mut placed = Vec::new();
    for block in blocks.iter().rev() {
        y -= height_of(block);
        placed.push((block.id, y));
        y -= space.gap;
        if y <= top {
            break;
        }
    }
    placed.reverse();
    placed
}
