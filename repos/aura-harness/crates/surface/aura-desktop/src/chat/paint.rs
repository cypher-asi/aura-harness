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
use super::fold::Folds;
use super::hits::{hit_in, mark_in, ChatHit};
use super::input::{InputCanvas, InputPainted, InputPen};
use super::layout::ChatLayouts;
use super::look::{ChatColors, Spacing};
use super::scroll::{place, Scroll};
use super::select::{light, Mark};
use super::thumbs::Thumbs;
use crate::geom::Point;
use crate::grid::{Metrics, Palette};
use crate::scene::{Layers, Quad};
use crate::text::TextSystem;
use aura_ui_terminal::view::chat::{ChatBlock, HostedChat};
use ratatui::layout::Rect;
use rustc_hash::FxHashMap;
use std::sync::Arc;
use std::time::Instant;

/// The chat to paint this frame.
#[derive(Clone, Copy)]
pub struct ChatCanvas<'a> {
    pub view: &'a HostedChat,
    /// The cells of the body to paint in
    pub clip: &'a [Rect],
    pub colors: ChatColors,
    /// Pixels the glide draws the chat higher than its rows, under a row
    pub slide: f32,
    /// The text selected, its first and last place
    pub selection: Option<(Mark, Mark)>,
    /// The input box's text and the strip's thumbnails, when handed over
    pub input: Option<InputCanvas<'a>>,
    /// When the frame is drawn, for a group of steps opening or closing
    pub now: Instant,
}

/// Pixels the light of a block a jump landed on reaches past it, and how
/// opaque it is.
const FLASH_MARGIN: f32 = 6.0;
const FLASH_ALPHA: u8 = 48;
/// How opaque the shade under selected text is.
const SELECTION_ALPHA: u8 = 80;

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
    /// The top and bottom of the body last frame, in the window
    body: (f32, f32),
    /// The input as last painted
    input: InputPainted,
    /// A group of steps opening or closing
    folds: Folds,
}

impl ChatPainter {
    /// Forget every painted block, as the atlas they point into changed.
    pub fn clear(&mut self) {
        self.blocks.clear();
        self.folds.clear();
    }

    /// A click asked to open or close the group of steps that is block
    /// `block`: it folds open or shut in the frames to come.
    pub const fn fold(&mut self, block: u64) {
        self.folds.request(block);
    }

    /// Whether a group of steps is opening or closing at `now`, so frames
    /// are to keep coming.
    pub fn folding(&self, now: Instant) -> bool {
        self.folds.active(now)
    }

    /// Blocks painted anew in the last frame.
    #[cfg(test)]
    pub const fn laid(&self) -> usize {
        self.laid
    }

    /// Text layouts made since the theme last changed, not taken from
    /// those kept.
    #[cfg(test)]
    pub fn layouts_made(&self) -> usize {
        self.layouts.as_ref().map_or(0, ChatLayouts::made)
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
        self.start_fold(canvas);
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
        let (blocks, laid, folds, now) =
            (&mut self.blocks, &mut self.laid, &self.folds, canvas.now);
        let placed = place(canvas.view, space, scroll, &mut |block| {
            folds.height(block.id, painted(blocks, laid, &mut pen, block), now)
        });
        let end = draw_placed(
            (&self.blocks, &self.folds),
            &placed,
            (&mut pen, now),
            &mut drawn,
        );
        let tail_top = end.map_or(top, |end| end + space.gap).min(bottom - tail);
        pen.mono(&canvas.view.tail, tail_top, &mut drawn);
        self.flash(canvas, &placed, &mut drawn);
        self.light(canvas, &placed, &mut drawn);
        self.body = (top, bottom);
        self.cut(canvas.clip, (origin, &metrics), &drawn, out);
        self.paint_input(canvas, (text, metrics), origin, out);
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

    /// The place in the text nearest `at`, in the window, as last
    /// painted: in the block at its height, or the first or last one on
    /// screen when it is above or below them.
    pub fn mark_at(&self, at: Point) -> Option<Mark> {
        let (id, top) = (self.shown.iter().rev())
            .find(|(_, top)| *top <= at.y)
            .or_else(|| self.shown.first())?;
        let kept = self.blocks.get(id)?;
        mark_in(*id, &kept.painted.spots, top.round(), at)
    }

    /// Each block on screen as last painted, and its spots.
    #[cfg(test)]
    pub fn painted_spots(&self) -> Vec<(u64, &[super::hits::Spot])> {
        (self.shown.iter())
            .filter_map(|(id, _)| Some((*id, self.blocks.get(id)?.painted.spots.as_slice())))
            .collect()
    }

    /// A point of the window a press at would put the caret before
    /// `mark`, as last painted.
    #[cfg(test)]
    pub fn point_of(&self, mark: Mark) -> Option<Point> {
        use super::hits::SpotKind;
        let top = self
            .shown
            .iter()
            .find(|(id, _)| *id == mark.block)?
            .1
            .round();
        let kept = self.blocks.get(&mark.block)?;
        let spot = (kept.painted.spots.iter())
            .find(|spot| spot.kind.text_part() == Some((mark.element, mark.part)))?;
        let [x0, y0, _, _] = spot.rect;
        let (x, y) = match &spot.kind {
            SpotKind::Text { layout, .. } => {
                let (line, x) = layout.caret(mark.byte);
                let line = layout.lines.get(line)?;
                (x, line.top + line.height / 2.0)
            }
            SpotKind::Cells { text, cell, .. } => {
                let columns = super::hits::columns_of(text.get(..mark.byte)?);
                (columns * cell, (spot.rect[3] - y0) / 2.0)
            }
            _ => return None,
        };
        Some(Point::new(x0 + x + 0.5, top + y0 + y))
    }

    /// The top of block `id` as last painted, in the window.
    #[cfg(test)]
    pub fn top_of(&self, id: u64) -> Option<f32> {
        (self.shown.iter()).find_map(|(shown, top)| (*shown == id).then_some(*top))
    }

    /// The top and bottom of the body as last painted, in the window.
    pub const fn body(&self) -> (f32, f32) {
        self.body
    }

    /// The input box's text and the strip's thumbnails, when handed over.
    fn paint_input(
        &mut self,
        canvas: &ChatCanvas<'_>,
        (text, metrics): (&mut TextSystem, Metrics),
        origin: Point,
        out: &mut Layers,
    ) {
        self.input = InputPainted::default();
        if let Some(input) = &canvas.input {
            let mut pen = InputPen {
                text,
                layouts: self.layouts.get_or_insert_with(ChatLayouts::new),
                thumbs: &mut self.thumbs,
                metrics,
                colors: canvas.colors,
                origin,
            };
            self.input = super::input::paint(&mut pen, input, out);
        }
    }

    /// The input as last painted.
    pub const fn input(&self) -> &InputPainted {
        &self.input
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
        self.folds.clear();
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

    /// Cut `drawn` to the cells of `clip` no menu covers, into `out`,
    /// keeping their pixels for the pointer.
    fn cut(&mut self, clip: &[Rect], at: (Point, &Metrics), drawn: &Layers, out: &mut Layers) {
        #[allow(clippy::cast_possible_truncation)]
        let open = (clip.iter())
            .map(|rect| pixels_of(*rect, at).map(|edge| edge as i32))
            .collect();
        self.open = open;
        clip_into(drawn, &self.open, out);
    }

    /// Shade the selected text of the blocks on screen, under the text.
    fn light(&self, canvas: &ChatCanvas<'_>, placed: &[(u64, f32)], drawn: &mut Layers) {
        let Some((first, last)) = canvas.selection.filter(|(first, last)| first != last) else {
            return;
        };
        let blocks = &canvas.view.doc.blocks;
        let place = |id: u64| blocks.iter().position(|block| block.id == id);
        let (Some(from), Some(to)) = (place(first.block), place(last.block)) else {
            return;
        };
        let [r, g, b, _] = canvas.colors.accent;
        let color = [r, g, b, SELECTION_ALPHA];
        let mut at = 0;
        for (id, top) in placed {
            // The blocks on screen come in the doc's order.
            let Some(index) = (blocks.iter().skip(at).position(|block| block.id == *id))
                .map(|index| index + at)
                .or_else(|| place(*id))
            else {
                continue;
            };
            at = index;
            if let Some(kept) = self.blocks.get(id) {
                let order = (index.cmp(&from), index.cmp(&to));
                let spots = &kept.painted.spots;
                light(
                    spots,
                    (*id, top.round()),
                    (first, last),
                    order,
                    (color, &mut drawn.under),
                );
            }
        }
    }

    /// Start the fold a click asked for, when the block it is on was
    /// painted at another revision than the doc's: the block as painted
    /// before the click goes to the fold, and is painted anew.
    fn start_fold(&mut self, canvas: &ChatCanvas<'_>) {
        let Some(id) = self.folds.take_request(canvas.now) else {
            return;
        };
        let blocks = &canvas.view.doc.blocks;
        let Some(block) = blocks.iter().find(|block| block.id == id) else {
            return;
        };
        if self
            .blocks
            .get(&id)
            .is_some_and(|kept| kept.revision != block.revision)
        {
            if let Some(old) = self.blocks.remove(&id) {
                self.folds.start(block, old.painted, canvas.now);
            }
        }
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

/// Draw the blocks `placed` into `drawn` as `kept` holds them, one
/// folding part way. Returns where the last of them ends.
fn draw_placed(
    (kept, folds): (&FxHashMap<u64, Kept>, &Folds),
    placed: &[(u64, f32)],
    (pen, now): (&mut Pen<'_>, Instant),
    drawn: &mut Layers,
) -> Option<f32> {
    let mut end = None;
    for &(id, top) in placed {
        let Some(kept) = kept.get(&id) else {
            continue;
        };
        let painted = &kept.painted;
        if !folds.draw((id, painted, top), (pen, now), drawn) {
            #[allow(clippy::cast_possible_truncation)]
            drawn.extend_lowered(&painted.layers, top.round() as i32);
        }
        end = Some(top + folds.height(id, painted.height, now));
    }
    end
}

/// The pixels of `cells`, the grid's top left at `origin`: left, top,
/// right and bottom.
pub(super) fn pixels_of(cells: Rect, (origin, metrics): (Point, &Metrics)) -> [f32; 4] {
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
pub(super) fn clip_into(drawn: &Layers, open: &[[i32; 4]], out: &mut Layers) {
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
