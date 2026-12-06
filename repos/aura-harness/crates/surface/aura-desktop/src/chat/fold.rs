//! A block opening or closing in the native chat: a group of steps, an
//! inbox message or a plan card, as the grid's lists do (`paint/fold.rs`,
//! decision 23 of `docs/desktop-native-chat.md`).
//!
//! A click on a block's row or chevron asks the App to open or close it,
//! and the App draws the block anew at its other length in the next
//! frame. Instead of switching at once, the block grows or shrinks to its
//! new height with the one fold motion ([`FOLD_MOTION`]), as the grid's
//! chevrons do, and the blocks around it move with it:
//!
//! - opening, the new rows are cut to the height reached so far;
//! - closing, the rows going are kept as they were painted before the
//!   click and cut to the gap as it closes under the rows that stay;
//! - the fold arrow turns from `▸` to `▾` or back (or between Carbon's
//!   fold icons): in a row of cells through the grid's brush like the
//!   rest of the rows, and beside prose through the same turning chevron
//!   (`chat/chevron.rs`).
//!
//! Nothing is laid out again for a fold: the block before the click is
//! the one the painter kept, and the block after it is painted once, as
//! any block whose revision moved. Folds made with keys switch at once.
//! The pointer, meanwhile, reaches what the frame drew: the rows going
//! while they are still in the gap, and nothing where the block is cut.
//! A fold started again while one of the same block is under way goes on
//! from the height and the turn it had reached.

use super::block::{Painted, Pen};
use super::chevron::FoldChevron;
use super::hits::{hit_in, ChatHit, Spot};
use crate::geom::Point;
use crate::scene::{Layers, Quad};
use crate::shapes::{self, ChevronFace};
use aura_ui::design::FOLD_MOTION;
use aura_ui_terminal::view::chat::{ChatBlock, Element};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use std::time::Instant;
use zui::motion::Transition;

/// The fold arrow on a block's first row.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Arrow {
    /// The element whose first row it is on: the block's rows, after its
    /// header when it opens a group; or the element that painted it
    element: usize,
    /// It points down: the group is open
    down: bool,
    place: Place,
}

/// Where a fold arrow is drawn, and how.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    /// In a row of cells, drawn through the grid's brush
    Cells {
        /// Its cell from the row's left
        column: u16,
        style: Style,
        /// Sketched (`▸`, `▾`) or Carbon's fold icons
        face: ChevronFace,
    },
    /// In pixels beside prose (an inbox message, a plan card), where the
    /// block as painted says ([`Painted::chevron`])
    Drawn,
}

/// A block opening or closing.
#[derive(Debug)]
struct Folding {
    block: u64,
    motion: Transition<f32>,
    /// The block as painted before the click, and what the pointer
    /// reaches in it
    before: Painted,
    /// The height it starts from
    from: f32,
    /// The arrow's turn, in degrees from pointing right
    degrees: (f32, f32),
    arrow: Option<Arrow>,
}

impl Folding {
    fn running(&self, now: Instant) -> bool {
        self.motion.running(now)
    }

    /// Its height at `now`, on its way to `to`.
    fn height(&self, to: f32, now: Instant) -> f32 {
        self.from + (to - self.from) * self.motion.progress(now)
    }

    /// How far round its arrow is at `now`.
    fn degrees(&self, now: Instant) -> f32 {
        let (from, to) = self.degrees;
        from + (to - from) * self.motion.progress(now)
    }

    /// What the pointer reaches `y` below the block's top at `now`, the
    /// block painted as `painted` once done: the rows [`Shown::draw`]
    /// draws there, by the same rounded edges. Nothing is drawn past the
    /// height reached; between the new height and it, the rows going.
    fn spots_at<'a>(&'a self, painted: &'a Painted, y: f32, now: Instant) -> Option<&'a [Spot]> {
        let height = self.height(painted.height, now);
        if y >= height.round() {
            None
        } else if height > painted.height && y >= painted.height.round() {
            Some(&self.before.spots)
        } else {
            Some(&painted.spots)
        }
    }
}

/// The fold a click asked for, and the one under way.
#[derive(Debug, Default)]
pub struct Folds {
    pending: Option<u64>,
    running: Option<Folding>,
}

impl Folds {
    /// A click asked to open or close block `block`.
    pub const fn request(&mut self, block: u64) {
        self.pending = Some(block);
    }

    /// Drop the fold under way, as the atlas its quads point into
    /// changed.
    pub fn clear(&mut self) {
        self.running = None;
    }

    /// Whether a fold is asked for or under way at `now`, so frames are
    /// to keep coming.
    pub fn active(&self, now: Instant) -> bool {
        self.pending.is_some() || self.running.as_ref().is_some_and(|f| f.running(now))
    }

    /// The block a click asked to fold, taken; a fold over by `now` is
    /// dropped.
    pub fn take_request(&mut self, now: Instant) -> Option<u64> {
        if self.running.as_ref().is_some_and(|f| !f.running(now)) {
            self.running = None;
        }
        self.pending.take()
    }

    /// Start folding `block`, painted as `old` before the click, at
    /// `now`. A fold of it still under way goes on from where it is.
    pub fn start(&mut self, block: &ChatBlock, old: Painted, now: Instant) {
        let arrow = arrow_of(block);
        let opens = arrow.is_none_or(|arrow| arrow.down);
        let under_way = self.current(block.id, now);
        let from = under_way.map_or(old.height, |f| f.height(old.height, now));
        let start = under_way.map_or(if opens { 0.0 } else { 90.0 }, |f| f.degrees(now));
        self.running = Some(Folding {
            block: block.id,
            motion: Transition::new(0.0, 1.0, now, FOLD_MOTION),
            before: old,
            from,
            degrees: (start, if opens { 90.0 } else { 0.0 }),
            arrow,
        });
    }

    /// The fold of block `id` under way at `now`.
    fn current(&self, id: u64, now: Instant) -> Option<&Folding> {
        (self.running.as_ref()).filter(|f| f.block == id && f.running(now))
    }

    /// How tall block `id`, `to` tall once it is done, is drawn at `now`.
    pub fn height(&self, id: u64, to: f32, now: Instant) -> f32 {
        self.current(id, now).map_or(to, |f| f.height(to, now))
    }

    /// What of block `id`, painted as `painted` with its top at `top`, is
    /// at `at` as drawn at `now`: while it folds, the rows drawn there
    /// and nothing where it is cut away.
    pub fn hit(
        &self,
        (id, painted, top): (u64, &Painted, f32),
        at: Point,
        now: Instant,
    ) -> Option<ChatHit> {
        let spots = match self.current(id, now) {
            Some(fold) => fold.spots_at(painted, at.y - top, now)?,
            None => &painted.spots,
        };
        hit_in(id, spots, top, at)
    }

    /// Draw block `id`, painted as `painted`, with its top at `top` into
    /// `out` when it is folding at `now`, its arrow turned part way.
    /// Returns whether it was.
    pub fn draw(
        &self,
        (id, painted, top): (u64, &Painted, f32),
        (pen, now): (&mut Pen<'_>, Instant),
        out: &mut Layers,
    ) -> bool {
        let Some(fold) = self.current(id, now) else {
            return false;
        };
        let degrees = fold.degrees(now);
        let arrow = fold
            .arrow
            .and_then(|arrow| ArrowAt::of(arrow, painted, pen));
        let shown = Shown {
            now: (&painted.layers, painted.height),
            before: &fold.before.layers,
            height: fold.height(painted.height, now),
            skip: arrow.map(ArrowAt::skip),
        };
        #[allow(clippy::cast_possible_truncation)]
        shown.draw(top.round() as i32, out);
        match arrow {
            Some(ArrowAt::Cells { cell, row_top, .. }) => {
                let row = [chevron_row(cell, degrees)];
                pen.mono(&row, top + row_top, out);
            }
            Some(ArrowAt::Drawn { chevron, .. }) => {
                pen.fold_chevron(chevron, (top.round(), degrees), &mut out.over);
            }
            None => {}
        }
        true
    }
}

/// A folding block's arrow, placed in the block as painted now.
#[derive(Debug, Clone, Copy)]
enum ArrowAt {
    /// In a row of cells whose top is `row_top`, in `cell`'s column and
    /// style, of its face; `skip` its cells
    Cells {
        cell: (u16, Style, ChevronFace),
        row_top: f32,
        skip: [f32; 4],
    },
    /// Drawn in pixels at `chevron`; `skip` its cells
    Drawn {
        chevron: FoldChevron,
        skip: [f32; 4],
    },
}

impl ArrowAt {
    /// Where `arrow` is in the block painted as `painted` with `pen`;
    /// `None` for a drawn arrow the block did not paint.
    fn of(arrow: Arrow, painted: &Painted, pen: &Pen<'_>) -> Option<Self> {
        let (cell_w, cell_h) = (pen.space.cell_w, pen.space.cell_h);
        match arrow.place {
            Place::Cells {
                column,
                style,
                face,
            } => {
                let row_top = painted.starts.get(arrow.element).map_or(0.0, |s| s.y);
                // Carbon's icons are drawn across two cells.
                let cells = if face == ChevronFace::Carbon {
                    2.0
                } else {
                    1.0
                };
                let x = pen.left + f32::from(column) * cell_w;
                let skip = [x, row_top, x + cell_w * cells, row_top + cell_h];
                Some(Self::Cells {
                    cell: (column, style, face),
                    row_top,
                    skip,
                })
            }
            Place::Drawn => {
                let chevron = painted.chevron?;
                let skip = chevron.cells(pen.space, 0.0);
                Some(Self::Drawn { chevron, skip })
            }
        }
    }

    /// The cells, from the block's top, whose quads are left out for the
    /// arrow drawn turning.
    const fn skip(self) -> [f32; 4] {
        match self {
            Self::Cells { skip, .. } | Self::Drawn { skip, .. } => skip,
        }
    }
}

/// What of a folding block is drawn.
struct Shown<'a> {
    /// The block as painted now, and its height
    now: (&'a Layers, f32),
    /// The block as painted before the click
    before: &'a Layers,
    /// How tall it is drawn
    height: f32,
    /// A cell of the block whose quads are left out: the arrow's
    skip: Option<[f32; 4]>,
}

impl Shown<'_> {
    /// The quads drawn into `out`, the block's top at `top`: the block as
    /// it is now cut to the height reached, the arrow's cell left out,
    /// then the rows going, from under it to that height.
    #[allow(clippy::cast_possible_truncation)]
    fn draw(&self, top: i32, out: &mut Layers) {
        let (now, now_height) = self.now;
        let rows = |y0: f32, y1: f32| top + y0.round() as i32..top + y1.round() as i32;
        let kept = |quad: &&Quad| !self.skip.is_some_and(|cell| centred_in(quad, cell));
        let clip = rows(0.0, self.height);
        let cut = |quad: &Quad| quad.lowered(top).clipped(clip.start, clip.end);
        out.under
            .extend(now.under.iter().filter(kept).filter_map(cut));
        out.over
            .extend(now.over.iter().filter(kept).filter_map(cut));
        if self.height > now_height {
            out.extend_clipped(self.before, top, rows(now_height, self.height));
        }
    }
}

/// Whether the middle of `quad` is inside `[left, top, right, bottom]`.
#[allow(clippy::cast_precision_loss)]
fn centred_in(quad: &Quad, [x0, y0, x1, y1]: [f32; 4]) -> bool {
    let x = quad.x as f32 + quad.w as f32 / 2.0;
    let y = quad.y as f32 + quad.h as f32 / 2.0;
    (x0..x1).contains(&x) && (y0..y1).contains(&y)
}

/// The fold arrow of `block`, if it has one: on the first row of its
/// steps, or the chevron of the inbox message or plan card it is.
fn arrow_of(block: &ChatBlock) -> Option<Arrow> {
    block
        .elements
        .iter()
        .enumerate()
        .find_map(|(element, kind)| match kind {
            Element::Mono(lines) => Some(cells_arrow(element, lines)),
            Element::Inbox { open, .. } => Some(Some(drawn(element, *open))),
            Element::PlanCard(card) => Some(Some(drawn(element, card.open))),
            _ => None,
        })?
}

/// A chevron element `element` draws in pixels, pointing down when `down`.
const fn drawn(element: usize, down: bool) -> Arrow {
    Arrow {
        element,
        down,
        place: Place::Drawn,
    }
}

/// The fold arrow on the first of `lines`, rows in cells that are element
/// `element`, if it has one.
fn cells_arrow(element: usize, lines: &[Line<'static>]) -> Option<Arrow> {
    let line = lines.first()?;
    let width = u16::try_from(line.width()).unwrap_or(u16::MAX).max(1);
    let mut row = Buffer::empty(Rect::new(0, 0, width, 1));
    aura_ui_terminal::zui_look::cell_lines::paragraph(
        &mut row,
        Rect::new(0, 0, width, 1),
        line.clone(),
        (0, false),
    );
    row.content.iter().zip(0..).find_map(|(cell, column)| {
        let (down, face) = shapes::fold_arrow(cell.symbol())?;
        Some(Arrow {
            element,
            down,
            place: Place::Cells {
                column,
                style: cell.style(),
                face,
            },
        })
    })
}

/// A row with only a chevron in cells, in column `column` and `style`,
/// of `face`, turned `degrees` from pointing right.
fn chevron_row((column, style, face): (u16, Style, ChevronFace), degrees: f32) -> Line<'static> {
    Line::from(vec![
        Span::raw(" ".repeat(usize::from(column))),
        Span::styled(shapes::chevron_in(face, degrees).to_string(), style),
    ])
}

#[cfg(test)]
mod tests;
