//! The native chat painted into the frame: the blocks on screen, laid
//! out and kept by id and revision, cut to the cells of the body no menu
//! covers.
//!
//! Only the blocks on screen are laid out. Following the end, the last
//! block sits at the bottom of the body and blocks are taken upward until
//! the body is full; scrolled up, the block the grid scrolled to sits at
//! the top, as far into it as the grid's rows say, and blocks are taken
//! downward.

use super::block::{Painted, Pen};
use super::hits::{hit_in, ChatHit};
use super::layout::ChatLayouts;
use super::look::{ChatColors, Spacing};
use super::scroll::{place, Scroll};
use super::thumbs::Thumbs;
use crate::geom::Point;
use crate::grid::{Metrics, Palette};
use crate::scene::{Layers, Quad};
use crate::text::TextSystem;
use aura_ui_terminal::view::chat::{ChatBlock, HostedChat};
use ratatui::layout::Rect;
use rustc_hash::FxHashMap;
use std::sync::Arc;

/// The chat to paint this frame.
#[derive(Clone, Copy)]
pub struct ChatCanvas<'a> {
    pub view: &'a HostedChat,
    /// The cells of the body to paint in
    pub clip: &'a [Rect],
    pub colors: ChatColors,
    /// Pixels the glide draws the chat higher than its rows, under a row
    pub slide: f32,
}

/// Pixels the light of a block a jump landed on reaches past it, and how
/// opaque it is.
const FLASH_MARGIN: f32 = 6.0;
const FLASH_ALPHA: u8 = 48;

/// A block as painted, and what it was painted for.
struct Kept {
    revision: u64,
    /// Left edge and width it was painted at, as bits
    frame: (u32, u32),
    painted: Painted,
}

/// Paints the chat, keeping each block's quads and layouts.
#[derive(Default)]
pub struct ChatPainter {
    layouts: Option<ChatLayouts>,
    blocks: FxHashMap<u64, Kept>,
    /// What the kept blocks were painted with
    basis: Option<(Metrics, ChatColors, u64)>,
    /// Blocks painted anew in the last frame
    laid: usize,
    thumbs: Thumbs,
    /// Each block on screen last frame and its top, for the pointer
    shown: Vec<(u64, f32)>,
    /// The body's pixels last frame that nothing covered
    open: Vec<[i32; 4]>,
}

impl ChatPainter {
    /// Forget every painted block, as the atlas they point into changed.
    pub fn clear(&mut self) {
        self.blocks.clear();
    }

    /// Blocks painted anew in the last frame.
    #[cfg(test)]
    pub const fn laid(&self) -> usize {
        self.laid
    }

    /// Paint `canvas` into `out`, the grid's top left at `origin`.
    pub fn paint(
        &mut self,
        canvas: &ChatCanvas<'_>,
        (text, metrics, palette): (&mut TextSystem, Metrics, Palette),
        origin: Point,
        out: &mut Layers,
    ) {
        self.laid = 0;
        self.rebase((metrics, canvas.colors, text.atlas().generation()));
        if self.thumbs.take_ready() {
            // Blocks painted with a placeholder get their thumbnail.
            self.blocks.clear();
        }
        let space = Spacing::of(&metrics);
        let [left, top, right, bottom] = pixels_of(canvas.view.body, (origin, &metrics));
        let mut pen = Pen {
            text,
            layouts: self.layouts.get_or_insert_with(ChatLayouts::new),
            metrics,
            palette,
            colors: canvas.colors,
            space,
            left: left + space.pad,
            width: (right - left - space.pad * 2.0).max(space.cell_w * 8.0),
            thumbs: &mut self.thumbs,
        };
        let mut drawn = Layers::default();
        let tail = pen.mono(&canvas.view.tail, 0.0, &mut Layers::default());
        let scroll = Scroll {
            top,
            bottom: bottom - tail,
            slide: canvas.slide,
        };
        let (blocks, laid) = (&mut self.blocks, &mut self.laid);
        let placed = place(canvas.view, space, scroll, &mut |block| {
            painted(blocks, laid, &mut pen, block)
        });
        for (id, block_top) in &placed {
            if let Some(kept) = self.blocks.get(id) {
                #[allow(clippy::cast_possible_truncation)]
                drawn.extend_lowered(&kept.painted.layers, block_top.round() as i32);
            }
        }
        let tail_top = placed
            .last()
            .and_then(|(id, at)| Some(at + self.blocks.get(id)?.painted.height + space.gap))
            .unwrap_or(top)
            .min(bottom - tail);
        pen.mono(&canvas.view.tail, tail_top, &mut drawn);
        self.flash(canvas, &placed, &mut drawn);
        #[allow(clippy::cast_possible_truncation)]
        let open = (canvas.clip.iter())
            .map(|rect| pixels_of(*rect, (origin, &metrics)).map(|edge| edge as i32))
            .collect();
        self.open = open;
        clip_into(&drawn, &self.open, out);
        self.shown = placed;
        self.forget_gone(&canvas.view.doc.blocks);
    }

    /// What is under the pointer at `at`, in the window, as last painted.
    pub fn hit(&self, at: Point) -> Option<ChatHit> {
        #[allow(clippy::cast_possible_truncation)]
        let (x, y) = (at.x.floor() as i32, at.y.floor() as i32);
        let open = (self.open.iter())
            .any(|[x0, y0, x1, y1]| (*x0..*x1).contains(&x) && (*y0..*y1).contains(&y));
        if !open {
            return None;
        }
        let (id, top) = self.shown.iter().rev().find(|(_, top)| *top <= at.y)?;
        let kept = self.blocks.get(id)?;
        hit_in(*id, &kept.painted.spots, top.round(), at)
    }

    /// Whether the pointer at `at` is over the chat as last painted.
    pub fn covers(&self, at: Point) -> bool {
        #[allow(clippy::cast_possible_truncation)]
        let (x, y) = (at.x.floor() as i32, at.y.floor() as i32);
        (self.open.iter())
            .any(|[x0, y0, x1, y1]| (*x0..*x1).contains(&x) && (*y0..*y1).contains(&y))
    }

    /// A point of the window where `want` is under the pointer, scanning
    /// what was painted two pixels at a time.
    #[cfg(test)]
    pub fn find(&self, want: impl Fn(&ChatHit) -> bool) -> Option<Point> {
        for (id, top) in &self.shown {
            let kept = self.blocks.get(id)?;
            for spot in &kept.painted.spots {
                let [x0, y0, x1, y1] = spot.rect;
                let mut y = top.round() + y0 + 1.0;
                while y < top.round() + y1 {
                    let mut x = x0 + 1.0;
                    while x < x1 {
                        let at = Point::new(x, y);
                        if self.hit(at).as_ref().is_some_and(&want) {
                            return Some(at);
                        }
                        x += 2.0;
                    }
                    y += 2.0;
                }
            }
        }
        None
    }

    /// Whether thumbnails are being decoded, so another frame should
    /// come soon to show them.
    pub fn waiting(&self) -> bool {
        self.thumbs.waiting()
    }

    /// Drop the painted blocks unless they were painted with `basis`. A
    /// layout keeps its spans' colors, so a theme switched while the app
    /// runs (`/theme`) lays everything out again.
    fn rebase(&mut self, basis: (Metrics, ChatColors, u64)) {
        if self.basis == Some(basis) {
            return;
        }
        if self.basis.is_some_and(|(_, colors, _)| colors != basis.1) {
            self.layouts = None;
        }
        self.blocks.clear();
        self.basis = Some(basis);
    }

    /// Light the block a jump just landed on, under its text.
    fn flash(&self, canvas: &ChatCanvas<'_>, placed: &[(u64, f32)], drawn: &mut Layers) {
        let Some(id) = canvas.view.flash else {
            return;
        };
        let Some((kept, top)) = (placed.iter())
            .find(|(placed, _)| *placed == id)
            .and_then(|(id, top)| Some((self.blocks.get(id)?, *top)))
        else {
            return;
        };
        let [r, g, b, _] = canvas.colors.accent;
        let (left, width) = (f32::from_bits(kept.frame.0), f32::from_bits(kept.frame.1));
        let (x0, x1) = (left - FLASH_MARGIN, left + width + FLASH_MARGIN);
        let (y0, y1) = (top - FLASH_MARGIN, top + kept.painted.height + FLASH_MARGIN);
        let band = Quad::solid(x0, y0, x1, y1, [r, g, b, FLASH_ALPHA]);
        drawn.under.extend(band.map(|quad| quad.rounded(6)));
    }

    /// Drop the blocks the doc no longer has.
    fn forget_gone(&mut self, blocks: &[Arc<ChatBlock>]) {
        if self.blocks.len() > blocks.len() {
            let ids: rustc_hash::FxHashSet<u64> = blocks.iter().map(|block| block.id).collect();
            self.blocks.retain(|id, _| ids.contains(id));
        }
    }
}

/// The height of `block`, painting it unless it was painted as it is.
fn painted(
    kept: &mut FxHashMap<u64, Kept>,
    laid: &mut usize,
    pen: &mut Pen<'_>,
    block: &ChatBlock,
) -> f32 {
    let frame = (pen.left.to_bits(), pen.width.to_bits());
    if let Some(kept) = kept.get(&block.id) {
        if kept.revision == block.revision && kept.frame == frame {
            return kept.painted.height;
        }
    }
    *laid += 1;
    let painted = pen.block(block);
    let height = painted.height;
    kept.insert(
        block.id,
        Kept {
            revision: block.revision,
            frame,
            painted,
        },
    );
    height
}

/// The pixels of `cells`, the grid's top left at `origin`: left, top,
/// right and bottom.
fn pixels_of(cells: Rect, (origin, metrics): (Point, &Metrics)) -> [f32; 4] {
    let (w, h) = (metrics.cell.width, metrics.cell.height);
    let edge = |at: f32, cells: u16, size: f32| (at + f32::from(cells) * size).round();
    [
        edge(origin.x, cells.x, w),
        edge(origin.y, cells.y, h),
        edge(origin.x, cells.right(), w),
        edge(origin.y, cells.bottom(), h),
    ]
}

/// `drawn` cut to the pixels of `open`, into `out`.
fn clip_into(drawn: &Layers, open: &[[i32; 4]], out: &mut Layers) {
    let cut = |quads: &[Quad], into: &mut Vec<Quad>| {
        for quad in quads {
            into.extend(
                open.iter()
                    .filter_map(|rect| crate::canvas::clipped(quad, *rect)),
            );
        }
    };
    cut(&drawn.under, &mut out.under);
    cut(&drawn.over, &mut out.over);
}
