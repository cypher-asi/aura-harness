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
//! The chat keeps a gap ([`Spacing::gap`], as between two blocks) at
//! each end. The one at the top is part of what scrolls: scrolled to the
//! top, the first block's top is a gap under the body's top, and
//! scrolled down the blocks run on to the body's top edge and are cut
//! there. The one at the bottom is a margin that stays put: the painter
//! hands [`place`] a [`Scroll::bottom`] a gap over the body's bottom and
//! cuts the blocks there, so following the end the last block (or the
//! working line under it) ends on it, and scrolled up nothing is drawn
//! under it either. The body's edges are the border lines around it,
//! not its cells' edges (`chat::rims`): the chat runs on into the border
//! row above to its stroke, or across a row a borderless theme leaves
//! blank. A conversation shorter than the body sits at its top, its gap
//! above it and the blank below its end.
//!
//! Scrolled near the end, the blocks under the anchor may end higher
//! than following would put the end when they are shorter in pixels than
//! in rows; the chat then sits as if following, rather than show less
//! than the end.
//!
//! A held view (`HostedChat::held`) is the exception: it stays on its
//! anchor however its blocks end, so blank rows kept for a message just
//! sent stay blank. The message just sent itself (`HostedChat::sent`)
//! heads the body, a gap under its top as a jump puts a block, and its
//! reply streams in below it, the blank under the end left blank, until
//! the reply runs into the margin over the bottom in pixels; from
//! then on the chat follows the end, moved on by only what ran over.
//! That switch is made here rather than where the grid makes it, as
//! the blocks are taller or shorter in pixels than in rows, so the
//! message never drops back down nor jumps
//! (`aura-ui-terminal/src/app/sent_top.rs`).
//!
//! While a drawer under the chat opens or closes, the chat is drawn
//! higher or lower than it is placed (`chat::paint::ride`), so more of it
//! shows above its top or below its bottom: [`Scroll::above`] and
//! [`Scroll::below`] take in the blocks there too, without moving any
//! block placed without them.

use super::look::Spacing;
use aura_ui_terminal::view::chat::{ChatAnchor, ChatBlock, HostedChat};
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// Where the chat is scrolled to this frame, for placing its blocks.
#[derive(Debug, Clone, Copy)]
pub struct Scroll {
    /// The body's top and the bottom blocks may reach, in pixels: a gap
    /// over the body's bottom, the margin kept blank under them
    pub top: f32,
    pub bottom: f32,
    /// Pixels of a grid row the chat is drawn higher than its rows say,
    /// the glide's slide
    pub slide: f32,
    /// Pixels over the top and under the bottom whose blocks are placed
    /// too, as they show while the chat is drawn lower or higher
    pub above: f32,
    pub below: f32,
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
    let sent = view.sent;
    if let Some(placed) = sent.and_then(|sent| under_sent(blocks, space, scroll, sent, height_of)) {
        return placed;
    }
    let anchor = view.anchor.filter(|_| !view.following).and_then(|anchor| {
        let first = blocks.iter().position(|b| b.id == anchor.block)?;
        Some((first, anchor))
    });
    let Some((first, anchor)) = anchor else {
        return follow(blocks, space, scroll, height_of).0;
    };
    let (mut placed, end) = from_anchor(blocks, space, scroll, (first, anchor), height_of);
    let over = over_anchor(blocks, space, scroll, (first, placed.first()), height_of);
    if !over.is_empty() {
        placed.splice(0..0, over);
    }
    if end >= scroll.bottom || view.held {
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

/// The blocks from the message just sent `sent` down, it a gap under
/// the top, when they end over the bottom (the margin under it); `None`
/// once they run past it, when the chat follows its end, or when the
/// message isn't shown.
fn under_sent(
    blocks: &[Arc<ChatBlock>],
    space: Spacing,
    scroll: Scroll,
    sent: u64,
    height_of: &mut dyn FnMut(&Arc<ChatBlock>) -> f32,
) -> Option<Placed> {
    let first = blocks.iter().position(|b| b.id == sent)?;
    let anchor = ChatAnchor {
        block: sent,
        rows: 0,
        of: 1,
    };
    // The view stands still on the message: the grid's glide is not
    // this view's.
    let still = Scroll {
        slide: 0.0,
        ..scroll
    };
    let (mut placed, end) = from_anchor(blocks, space, still, (first, anchor), height_of);
    if end > scroll.bottom {
        return None;
    }
    let over = over_anchor(blocks, space, still, (first, placed.first()), height_of);
    placed.splice(0..0, over);
    Some(placed)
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
    // Every block has its gap above it, the first one's at the chat's top.
    let unit = gap + height_of(&blocks[first]);
    // Pixels per grid row of the anchor block, for the slide.
    #[allow(clippy::cast_precision_loss)]
    let scale = unit / (anchor.of.max(1) as f32 * space.cell_h);
    let mut y = scroll.top - anchor.share() * unit - scroll.slide * scale;
    let mut placed = Vec::new();
    for block in blocks.iter().skip(first) {
        y += gap;
        let height = height_of(block);
        placed.push((block.id, y));
        y += height;
        if y >= scroll.bottom + scroll.below {
            break;
        }
    }
    (placed, y)
}

/// The blocks over the anchor block `first`, placed at its top, that
/// show as far up as [`Scroll::above`] reaches over the top; none without
/// that reach.
fn over_anchor(
    blocks: &[Arc<ChatBlock>],
    space: Spacing,
    scroll: Scroll,
    (first, placed): (usize, Option<&(u64, f32)>),
    height_of: &mut dyn FnMut(&Arc<ChatBlock>) -> f32,
) -> Placed {
    let Some(&(_, mut y)) = placed.filter(|_| scroll.above > 0.0) else {
        return Vec::new();
    };
    let reach = scroll.top - scroll.above;
    let mut over = Vec::new();
    // Each block has its gap above it.
    for block in blocks.get(..first).unwrap_or_default().iter().rev() {
        if y <= reach {
            break;
        }
        y -= space.gap + height_of(block);
        over.push((block.id, y));
    }
    over.reverse();
    over
}

/// The blocks as the chat follows its end, and where the end is: the
/// last block ends on the bottom, the margin under it, unless the whole
/// conversation is shorter than the body, when it starts a gap under the
/// top instead.
fn follow(
    blocks: &[Arc<ChatBlock>],
    space: Spacing,
    scroll: Scroll,
    height_of: &mut dyn FnMut(&Arc<ChatBlock>) -> f32,
) -> (Placed, f32) {
    let reach = scroll.top - scroll.above.max(0.0);
    let end = scroll.bottom;
    let mut placed = from_end(blocks, space, reach, end, height_of);
    let short = placed.len() == blocks.len();
    let lift = match placed.first() {
        Some((_, first)) if short => (first - scroll.top - space.gap).max(0.0),
        Some(_) => 0.0,
        None => return (placed, scroll.top),
    };
    for (_, top) in &mut placed {
        *top -= lift;
    }
    (placed, end - lift)
}

/// The blocks up from the end, the last one ending on `end`, as far up
/// as `top`.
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
