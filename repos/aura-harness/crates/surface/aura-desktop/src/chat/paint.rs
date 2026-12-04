//! The native chat painted into the frame: the blocks on screen, laid
//! out and kept by id and revision, cut to the cells of the body no menu
//! covers.
//!
//! Only the blocks on screen are laid out. Following the end, the last
//! block sits at the bottom of the body and blocks are taken upward until
//! the body is full; scrolled up, the block the grid scrolled to sits at
//! the top, as far into it as the grid's rows say, and blocks are taken
//! downward.
//!
//! The body runs on past its cells into the border rows above and below
//! them, to each line's stroke or across a blank row ([`Rims`]), so no
//! half row stays empty between the chat and its bar or the input.

use super::block::Pen;
use super::fold::Folds;
use super::hits::{mark_in, ChatHit};
use super::hover::underline_link;
use super::input::{InputCanvas, InputPainted, InputPen};
use super::kept::{painted, Kept, Laid};
use super::layout::ChatLayouts;
use super::look::{ChatColors, Spacing};
use super::pixels::{clip_into, pixels_of};
use super::rims::{GridCells, Rims};
use super::scroll::{place, Scroll};
use super::select::{ink_selected, light, Mark};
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

#[cfg(test)]
mod probe;

/// The chat to paint this frame.
#[derive(Clone, Copy)]
pub struct ChatCanvas<'a> {
    /// The conversation, when one is on screen: an empty, loading or
    /// welcome chat and the terminal have none, but still hand their
    /// input over
    pub view: Option<&'a HostedChat>,
    /// The cells of the body to paint in
    pub clip: &'a [Rect],
    /// The grid as drawn, whose border rows the chat runs on into
    pub grid: GridCells<'a>,
    pub colors: ChatColors,
    /// Pixels the glide draws the chat higher than its rows, under a row
    pub slide: f32,
    /// The text selected, its first and last place
    pub selection: Option<(Mark, Mark)>,
    /// The link under the pointer, by its block's id and its index in
    /// the block: underlined on every line it is on
    pub hovered_link: Option<(u64, usize)>,
    /// The input box's text and the strip's thumbnails, when handed over
    pub input: Option<InputCanvas<'a>>,
    /// When the frame is drawn, for a group of steps opening or closing
    pub now: Instant,
}

/// Pixels the light of a block a jump landed on reaches past it, and how
/// opaque it is.
const FLASH_MARGIN: f32 = 6.0;
const FLASH_ALPHA: u8 = 48;

/// Paints the chat, keeping each block's quads and layouts.
#[derive(Default)]
pub struct ChatPainter {
    layouts: Option<ChatLayouts>,
    blocks: FxHashMap<u64, Kept>,
    /// What the kept blocks were painted with
    basis: Option<(Metrics, ChatColors, u64)>,
    /// Blocks and elements painted anew in the last frame
    laid: Laid,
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
    /// When the last frame was drawn, for the pointer over a fold
    drawn_at: Option<Instant>,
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
        self.laid.blocks
    }

    /// Elements painted anew in the last frame, not kept from the
    /// revision of their block painted before.
    #[cfg(test)]
    pub const fn elements_laid(&self) -> usize {
        self.laid.elements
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
        self.laid = Laid::default();
        self.rebase((metrics, canvas.colors, text.atlas().generation()));
        // Before a thumbnail's clear below: the fold takes the block as
        // painted before the click from the blocks kept.
        if let Some(view) = canvas.view {
            self.start_fold(view, canvas.now);
        }
        if self.thumbs.take_ready() {
            // Blocks painted with a placeholder get their thumbnail.
            self.blocks.clear();
        }
        match canvas.view {
            Some(view) => {
                self.paint_view((view, canvas), (&mut *text, metrics, palette), origin, out);
            }
            None => self.forget_view(),
        }
        self.paint_input(canvas, (text, metrics), origin, out);
        self.drawn_at = Some(canvas.now);
    }

    /// Forget what was painted in an earlier frame, as nothing of the
    /// chat is painted in this one: the pointer and the input method
    /// never read where a conversation or an input was frames ago. The
    /// blocks are kept, for when the conversation comes back.
    pub fn forget_frame(&mut self) {
        self.forget_view();
        self.input = InputPainted::default();
    }

    /// No conversation on screen: nothing of it is under the pointer.
    /// Its blocks are kept, for when it comes back.
    fn forget_view(&mut self) {
        self.shown.clear();
        self.open.clear();
        self.body = (0.0, 0.0);
    }

    /// Paint the conversation `view` of `canvas` into `out`.
    fn paint_view(
        &mut self,
        (view, canvas): (&HostedChat, &ChatCanvas<'_>),
        (text, metrics, palette): (&mut TextSystem, Metrics, Palette),
        origin: Point,
        out: &mut Layers,
    ) {
        let space = Spacing::of(&metrics);
        // The blocks run on past the body's cells to the border lines.
        let rims = Rims::of(view.body, canvas.clip, canvas.grid, (origin, &metrics));
        let (top, bottom) = (rims.top, rims.bottom);
        // The text keeps to the grid's column: the chat's side padding,
        // width limit and centering.
        let [left, _, right, _] = pixels_of(view.text, (origin, &metrics));
        let mut pen = Pen {
            text,
            layouts: self.layouts.get_or_insert_with(ChatLayouts::new),
            metrics,
            palette,
            colors: canvas.colors,
            space,
            left,
            gutter: f32::from(view.gutter) * space.cell_w,
            width: (right - left).max(space.cell_w * 8.0),
            thumbs: &mut self.thumbs,
        };
        let mut drawn = Layers::default();
        let tail = pen.mono(&view.tail, 0.0, &mut Layers::default());
        // The working line comes a gap under the last block.
        let under = if tail > 0.0 { tail + space.gap } else { 0.0 };
        let scroll = Scroll {
            top,
            bottom: bottom - under,
            slide: canvas.slide,
        };
        let (blocks, laid, folds, now) =
            (&mut self.blocks, &mut self.laid, &self.folds, canvas.now);
        let placed = place(view, space, scroll, &mut |block| {
            folds.height(block.id, painted(blocks, laid, &mut pen, block), now)
        });
        let copied = (view.copied, view.copied_row.as_ref());
        let end = draw_placed(
            (&self.blocks, &self.folds, copied),
            (&placed, (top, bottom)),
            (&mut pen, now),
            &mut drawn,
        );
        let tail_top = end.map_or(top, |end| end + space.gap).min(bottom - tail);
        pen.mono(&view.tail, tail_top, &mut drawn);
        self.flash((view, canvas.colors), &placed, &mut drawn);
        self.light((view, canvas), &placed, &mut drawn);
        self.underline(canvas, (&placed, metrics.font_size), &mut drawn);
        self.body = (top, bottom);
        self.cut((canvas.clip, rims.strips), (origin, &metrics), &drawn, out);
        self.shown = placed;
        self.forget_gone(&view.doc.blocks);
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
        let drawn_at = self.drawn_at?;
        (self.folds).hit((*id, &kept.painted, top.round()), at, drawn_at)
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

    /// Whether thumbnails are being decoded, so another frame should
    /// come soon to show them.
    pub fn waiting(&self) -> bool {
        self.thumbs.waiting()
    }

    /// Block until the thumbnails asked for are decoded; the next frame
    /// takes them.
    #[cfg(test)]
    pub fn wait_for_thumbnails(&mut self) {
        self.thumbs.wait_decoded();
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
    fn flash(
        &self,
        (view, colors): (&HostedChat, ChatColors),
        placed: &[(u64, f32)],
        drawn: &mut Layers,
    ) {
        let Some(id) = view.flash else {
            return;
        };
        let Some((kept, top)) = (placed.iter())
            .find(|(placed, _)| *placed == id)
            .and_then(|(id, top)| Some((self.blocks.get(id)?, *top)))
        else {
            return;
        };
        let [r, g, b, _] = colors.accent;
        let (left, width) = kept.reach();
        let (x0, x1) = (left - FLASH_MARGIN, left + width + FLASH_MARGIN);
        let (y0, y1) = (top - FLASH_MARGIN, top + kept.painted.height + FLASH_MARGIN);
        let band = Quad::solid(x0, y0, x1, y1, [r, g, b, FLASH_ALPHA]);
        drawn.under.extend(band.map(|quad| quad.rounded(6)));
    }

    /// Cut `drawn` to the cells of `clip` no menu covers and the pixels
    /// of the border rows open to it, `rims`, into `out`, keeping them
    /// for the pointer.
    fn cut(
        &mut self,
        (clip, rims): (&[Rect], Vec<[i32; 4]>),
        at: (Point, &Metrics),
        drawn: &Layers,
        out: &mut Layers,
    ) {
        #[allow(clippy::cast_possible_truncation)]
        let cells = (clip.iter()).map(|rect| pixels_of(*rect, at).map(|edge| edge as i32));
        self.open = cells.chain(rims).collect();
        clip_into(drawn, &self.open, out);
    }

    /// Fill the selected text of the blocks on screen with the accent,
    /// under the text, and ink its glyphs to read on it.
    fn light(
        &self,
        (view, canvas): (&HostedChat, &ChatCanvas<'_>),
        placed: &[(u64, f32)],
        drawn: &mut Layers,
    ) {
        let Some((first, last)) = canvas.selection.filter(|(first, last)| first != last) else {
            return;
        };
        let blocks = &view.doc.blocks;
        let place = |id: u64| blocks.iter().position(|block| block.id == id);
        let (Some(from), Some(to)) = (place(first.block), place(last.block)) else {
            return;
        };
        let color = canvas.colors.accent;
        let shaded = drawn.under.len();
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
        let shades = drawn.under.get(shaded..).unwrap_or_default();
        ink_selected(&mut drawn.over, shades, canvas.colors.selected_text);
    }

    /// Underline the link under the pointer, when its block is on screen
    /// and no group of steps is folding (the blocks move under it then).
    fn underline(
        &self,
        canvas: &ChatCanvas<'_>,
        (placed, font_size): (&[(u64, f32)], f32),
        drawn: &mut Layers,
    ) {
        let Some((id, link)) = canvas.hovered_link else {
            return;
        };
        if self.folds.active(canvas.now) {
            return;
        }
        let Some((kept, top)) = (placed.iter())
            .find(|(placed, _)| *placed == id)
            .and_then(|(id, top)| Some((self.blocks.get(id)?, top.round())))
        else {
            return;
        };
        let thickness = crate::theme::underline_thickness(font_size);
        underline_link(
            &kept.painted.spots,
            (top, link),
            thickness,
            &mut drawn.under,
        );
    }

    /// Start the fold a click asked for, when the block it is on was
    /// painted at another revision than the doc's: the block as painted
    /// before the click goes to the fold, and is painted anew.
    fn start_fold(&mut self, view: &HostedChat, now: Instant) {
        let Some(id) = self.folds.take_request(now) else {
            return;
        };
        let blocks = &view.doc.blocks;
        let Some(block) = blocks.iter().find(|block| block.id == id) else {
            return;
        };
        if self
            .blocks
            .get(&id)
            .is_some_and(|kept| kept.block.revision != block.revision)
        {
            if let Some(old) = self.blocks.remove(&id) {
                self.folds.start(block, old.painted, now);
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

/// Draw what of the blocks `placed` shows in the body between its top
/// and bottom into `drawn`, as `kept` holds them, one folding part way.
/// Returns where the last of them ends.
fn draw_placed(
    (kept, folds, copied): (&FxHashMap<u64, Kept>, &Folds, super::code::Copied<'_>),
    (placed, body): (&[(u64, f32)], (f32, f32)),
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
            painted.lowered_into(top.round() as i32, body, drawn);
        }
        end = Some(top + folds.height(id, painted.height, now));
    }
    super::code::mark_copied(copied, (kept, placed), pen, drawn);
    end
}
