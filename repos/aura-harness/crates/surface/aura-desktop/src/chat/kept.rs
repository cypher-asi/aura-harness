//! Blocks as painted, kept by id with the revision and frame they were
//! painted for.
//!
//! A block painted again at a new revision keeps the quads of the
//! elements it shares from the start with the revision painted before
//! ([`Pen::block`]), so a streaming reply paints only its open end
//! each frame instead of every element it has.

use super::block::{Painted, Pen};
use aura_ui_terminal::view::chat::ChatBlock;
use rustc_hash::FxHashMap;
use std::sync::Arc;

/// A block as painted, and what it was painted for.
pub(super) struct Kept {
    /// The block as it was painted
    pub(super) block: Arc<ChatBlock>,
    /// Left edge, width and avatar gutter it was painted at, as bits
    pub(super) frame: (u32, u32, u32),
    pub(super) painted: Painted,
}

impl Kept {
    /// The left edge and width the block reaches across, its avatar's
    /// gutter included.
    pub(super) fn reach(&self) -> (f32, f32) {
        let (left, width, gutter) = self.frame;
        let gutter = f32::from_bits(gutter);
        (
            f32::from_bits(left) - gutter,
            f32::from_bits(width) + gutter,
        )
    }
}

/// What painting blocks cost in a frame.
#[derive(Default, Clone, Copy)]
pub(super) struct Laid {
    /// Blocks painted anew
    pub(super) blocks: usize,
    /// Elements of them painted anew, not kept from an earlier revision
    pub(super) elements: usize,
}

/// The height of `block`, painting it unless it was painted as it is.
pub(super) fn painted(
    kept: &mut FxHashMap<u64, Kept>,
    laid: &mut Laid,
    pen: &mut Pen<'_>,
    block: &Arc<ChatBlock>,
) -> f32 {
    let frame = (
        pen.left.to_bits(),
        pen.width.to_bits(),
        pen.gutter.to_bits(),
    );
    // Painted at another width, nothing of the block holds.
    let before = kept.remove(&block.id).filter(|old| old.frame == frame);
    if let Some(old) = before
        .as_ref()
        .filter(|old| old.block.revision == block.revision)
    {
        let height = old.painted.height;
        kept.extend(before.map(|old| (block.id, old)));
        return height;
    }
    let (painted, anew) = pen.block(block, before.map(|old| (old.block, old.painted)));
    laid.blocks += 1;
    laid.elements += anew;
    let height = painted.height;
    kept.insert(
        block.id,
        Kept {
            block: Arc::clone(block),
            frame,
            painted,
        },
    );
    height
}
