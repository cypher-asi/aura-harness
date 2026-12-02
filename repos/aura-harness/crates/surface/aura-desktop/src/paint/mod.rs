//! The window as quads: the tab bar, the grid's rows, the panels' title
//! bars and the cursor, laid out into one [`Scene`] a frame.
//!
//! A row is one rectangle per run of background color, one shaped run
//! per stretch of same-styled ASCII, box, block, braille and status
//! characters as shapes, and the chat's prose flowing in the
//! proportional face. A row is painted in pieces, cut at the panels'
//! borders, and a piece's quads are kept by what it holds ([`RowCache`]),
//! so a frame shapes only the pieces whose content is new, and a piece
//! that scrolled is the same quads lower down.
//!
//! Every background, line and shape of the frame comes before any of its
//! text: text is never covered by the background of the row below it.
//! What is drawn over a list band comes after all of it, so it covers the
//! text under it.
//!
//! The side panels' lists and documents the terminal UI hands over as
//! views are painted from those ([`panels`]), not from the grid's cells.

// Cell coordinates become pixel positions.
#![allow(clippy::cast_precision_loss)]

mod bands;
mod bleed;
mod brush;
mod cells;
mod fold;
mod motion;
mod notice;
pub mod panels;

#[cfg(test)]
pub(crate) use bands::band_row_span;
pub use bands::cell_in_bands;
pub use cells::paint_cells;
pub(crate) use fold::{eased, rows_of, Fold, TURN};
pub use panels::PanelList;

use crate::canvas::workflow::WorkflowCanvas;
use crate::canvas::Canvas;
use crate::chrome::Chrome;
use crate::geom::{rgba, Point, Size};
use crate::grid::{Metrics, Palette};
use crate::scene::{Layers, RowCache, Scene};
use crate::tab_bar::{self, Bar};
use crate::text::{self, TextSystem};
use aura_ui_terminal::{ContentRun, ListBand, ProseRow, TextSlide};
use bleed::Borders;
use brush::{content_columns, cut, prose_at, prose_columns, Brush, Row};
use ratatui::buffer::Cell;
use ratatui::layout::{Position, Rect};
use std::ops::Range;

/// What one frame shows.
pub struct View<'a> {
    /// The window, in pixels
    pub size: Size,
    /// The grid's cells, row after row
    pub cells: &'a [Cell],
    pub cols: u16,
    pub rows: u16,
    /// Rows of chat prose, set in the proportional face
    pub prose: &'a [ProseRow],
    /// Panel item lines set in the proportional face at the grid's size
    pub content: &'a [ContentRun],
    /// The panels, in cells: rows are painted in pieces cut at their
    /// borders
    pub panes: &'a [Rect],
    /// The single-line lists drawn at their taller pitch
    pub bands: &'a [ListBand],
    /// The side panels' lists drawn from their views, which their bands
    /// paint instead of the grid's cells
    pub lists: &'a [PanelList],
    /// The cell the cursor is on, while it shows
    pub cursor: Option<Position>,
    pub metrics: Metrics,
    pub palette: Palette,
    /// The strip above the grid
    pub bar: &'a Bar,
    /// The panels' title bars, over the cells
    pub chrome: &'a Chrome,
    /// The chat's body drawn higher than its cells, while it scrolls by
    /// pixels
    pub slide: Option<Slide<'a>>,
    /// Status lines sliding up into a new phrase
    pub slides: &'a [TextSlide],
    /// The GRAPH tab's canvas, over the blank cells left for it
    pub canvas: Option<Canvas<'a>>,
    /// An open workflow's canvas, over the blank cells left for it
    pub workflow: Option<WorkflowCanvas<'a>>,
    /// The context ring and its card, over the blank cells at the right
    /// end of the footer
    pub context: Option<&'a aura_ui_terminal::ContextIndicator>,
    /// A list opening or closing under its chevron, drawn part way
    pub fold: Option<Fold<'a>>,
    /// The chat's conversation, over the blank cells left for it
    pub chat: Option<crate::chat::ChatCanvas<'a>>,
}

/// The chat's body, part of a row up from where its cells are.
#[derive(Clone, Copy)]
pub struct Slide<'a> {
    /// The body, in cells
    pub body: Rect,
    /// Pixels higher, less than a row
    pub by: i32,
    /// The row below the body's last, which comes into view: its cells,
    /// as wide as the grid, and its prose
    pub next: &'a [Cell],
    pub next_prose: Option<&'a ProseRow>,
}

/// What the kept rows were painted for, besides their cells.
#[derive(Clone, Copy, PartialEq)]
struct Basis {
    metrics: Metrics,
    palette: Palette,
    /// Left edge of the grid
    origin: f32,
    atlas: u64,
}

/// Turns [`View`]s into [`Scene`]s, keeping what the next frame can use.
#[derive(Default)]
pub struct Painter {
    rows: RowCache,
    /// Pieces of the rows of lists, painted a list row tall, one cache
    /// for each height a list row is painted at
    tall_rows: bands::TallRows,
    basis: Option<Basis>,
    frame: Layers,
    /// What covers the rest of the frame, text included: rows drawn over
    /// a list band
    top: Layers,
    scratch: Layers,
    scene: Scene,
    built: usize,
    /// Where the row being painted is cut
    cuts: Vec<usize>,
    /// The native chat's blocks as painted
    chat: crate::chat::ChatPainter,
}

impl Painter {
    /// The chat the window draws, as last painted.
    pub const fn chat(&self) -> &crate::chat::ChatPainter {
        &self.chat
    }

    /// The chat the window draws, to ask a group of steps to fold.
    pub const fn chat_mut(&mut self) -> &mut crate::chat::ChatPainter {
        &mut self.chat
    }

    /// The scene of `view`, with the process's fonts and atlas.
    pub fn paint(&mut self, view: &View<'_>) -> &Scene {
        text::with(|text| self.paint_with(view, text));
        &self.scene
    }

    /// The scene of `view`, with the fonts and the atlas of `text`.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn paint_with(&mut self, view: &View<'_>, text: &mut TextSystem) -> &Scene {
        self.lay_out(view, text);
        if self.basis.map(|basis| basis.atlas) != Some(text.atlas().generation()) {
            // The atlas filled up and started over while the frame was
            // laid out, so its earlier quads point at other pixels now.
            // Once more, into the emptied atlas.
            self.lay_out(view, text);
        }
        self.scene.begin(
            view.size.width.max(0.0) as u32,
            view.size.height.max(0.0) as u32,
            rgba(view.palette.bg),
        );
        self.scene.quads.extend_from_slice(&self.frame.under);
        self.scene.quads.extend_from_slice(&self.frame.over);
        self.scene.quads.extend_from_slice(&self.top.under);
        self.scene.quads.extend_from_slice(&self.top.over);
        if let Some(fold) = view.fold.as_ref() {
            fold::apply(&mut self.scene.quads, view, fold);
        }
        &self.scene
    }

    /// The scene last painted.
    pub const fn scene(&self) -> &Scene {
        &self.scene
    }

    /// How many pieces of rows the last frame had to paint anew.
    pub const fn built(&self) -> usize {
        self.built
    }

    /// Move the spinner, aura and shimmer quads already painted to
    /// animation frame `frame`, without painting the grid again.
    pub fn apply_motion(&mut self, frame: usize) {
        text::with(|text| self.apply_motion_with(frame, text));
    }

    /// [`Self::apply_motion`] with the fonts and atlas of `text`.
    pub fn apply_motion_with(&mut self, frame: usize, text: &mut crate::text::TextSystem) {
        motion::apply(&mut self.scene.quads, text.atlas_mut(), frame);
    }

    #[allow(clippy::cast_possible_truncation)]
    fn lay_out(&mut self, view: &View<'_>, text: &mut TextSystem) {
        let (metrics, palette) = (view.metrics, view.palette);
        let bar = tab_bar::height(&metrics);
        let area = Size::new(view.size.width, (view.size.height - bar).max(0.0));
        let origin = metrics.origin(area, view.cols);
        self.rebase(metrics, palette, origin.x, text);

        self.frame.clear();
        self.top.clear();
        view.bar.quads(text, &mut self.frame);

        // Rows start on whole pixels: the origin and the bar are whole,
        // and so is a cell's height.
        let top = (bar + origin.y) as i32;
        let height = metrics.cell.height as i32;
        let mut brush = Brush {
            text,
            metrics,
            palette,
            origin: origin.x,
            corner: 0,
        };
        self.paint_rows(&mut brush, view, top, height);

        if let Some(canvas) = &view.canvas {
            let grid = Point::new(origin.x, bar + origin.y);
            canvas.quads(brush.text, metrics, grid, &mut self.frame);
        }
        if let Some(chat) = &view.chat {
            let grid = Point::new(origin.x, bar + origin.y);
            self.chat
                .paint(chat, (brush.text, metrics, palette), grid, &mut self.frame);
        }
        if let Some(workflow) = &view.workflow {
            let grid = Point::new(origin.x, bar + origin.y);
            workflow.quads(brush.text, metrics, grid, &mut self.frame);
        }
        view.chrome.quads(brush.text, &mut self.frame, bar);
        if let Some(indicator) = view.context {
            let grid = Point::new(origin.x, bar + origin.y);
            crate::context::paint(indicator, brush.text, metrics, grid, palette, &mut self.top);
        }

        let on_grid = |at: &Position| at.x < view.cols && at.y < view.rows;
        if let Some(at) = view.cursor.filter(on_grid) {
            let index = usize::from(at.y) * usize::from(view.cols) + usize::from(at.x);
            self.scratch.clear();
            brush.cursor(&mut self.scratch, at.x, view.cells.get(index));
            self.frame
                .extend_lowered(&self.scratch, top + i32::from(at.y) * height);
        }
        self.built = self.rows.finish_frame() + self.tall_rows.finish_frame();
    }

    /// Drop the kept rows unless they were painted for the same metrics,
    /// palette, origin and atlas; clear the atlas when zoomed.
    fn rebase(&mut self, metrics: Metrics, palette: Palette, origin: f32, text: &mut TextSystem) {
        if self.basis.is_some_and(|basis| basis.metrics != metrics) {
            // Zoomed: nothing in the atlas is the size of anything drawn
            // from here on.
            text.atlas_mut().clear();
        }
        let basis = Basis {
            metrics,
            palette,
            origin,
            atlas: text.atlas().generation(),
        };
        if self.basis != Some(basis) {
            self.rows.clear();
            self.tall_rows.clear();
            self.chat.clear();
            self.basis = Some(basis);
        }
    }

    /// The grid's rows from `top`, each `height` pixels, and the row
    /// sliding in under a sliding body.
    fn paint_rows(&mut self, brush: &mut Brush<'_>, view: &View<'_>, top: i32, height: i32) {
        let width = usize::from(view.cols).max(1);
        let lines = view.cells.chunks_exact(width).take(usize::from(view.rows));
        let slide = view.slide.filter(|slide| slide.by > 0);
        let sliding = slide.map(|slide| {
            let body = slide.body;
            let clip = top + i32::from(body.y) * height..top + i32::from(body.bottom()) * height;
            (body, slide.by, clip)
        });
        let mut row_top = top;
        for (index, cells) in lines.enumerate() {
            let y = u16::try_from(index).unwrap_or(u16::MAX);
            let body = sliding
                .clone()
                .filter(|(body, ..)| body.y <= y && y < body.bottom());
            let row = Painted {
                cells,
                prose: prose_at(view.prose, index),
                content: content_columns(view.content, index),
                top: row_top,
                y,
                bands: view.bands,
                lists: view.lists,
                slides: view.slides,
                grid: view.cells,
            };
            self.paint_row(brush, &row, view.panes, (body, false));
            row_top += height;
        }
        if let (Some(slide), Some(sliding)) = (slide, sliding) {
            if slide.next.len() == width {
                let row = Painted {
                    cells: slide.next,
                    prose: slide.next_prose,
                    content: Vec::new(),
                    top: top + i32::from(slide.body.bottom()) * height,
                    y: 0,
                    bands: &[],
                    lists: &[],
                    slides: &[],
                    grid: &[],
                };
                self.paint_row(brush, &row, &[], (Some(sliding), true));
            }
        }
    }

    /// Paint `row` piece by piece, cut at the borders of the `panes` that
    /// cross it, the fills beside a border run on to its line. The pieces
    /// inside a sliding `body` go up by its slide, cut to its pixel rows;
    /// with `only_body`, the others are left out.
    #[allow(clippy::cast_possible_truncation)]
    fn paint_row(
        &mut self,
        brush: &mut Brush<'_>,
        row: &Painted<'_>,
        panes: &[Rect],
        (body, only_body): (Option<Sliding>, bool),
    ) {
        let cells = row.cells;
        let flow = row
            .prose
            .map(|p| prose_columns(p, cells.len()))
            .filter(|columns| !columns.is_empty());
        let edges = body.as_ref().map(|(body, ..)| *body);
        cut(
            &mut self.cuts,
            (panes, edges),
            row.y,
            cells.len(),
            flow.as_ref(),
        );
        bands::cut_bands(&mut self.cuts, row.bands, row.y, cells.len());
        let mut looks = None;
        let cuts = std::mem::take(&mut self.cuts);
        for piece in cuts.windows(2) {
            let columns = piece[0]..piece[1];
            let borders = Borders::of(panes, row.y, &columns);
            let band = bands::band_at(row.bands, row.y, &columns);
            if band.is_some_and(|band| self.paint_in_band(brush, row, band, (&columns, borders))) {
                continue;
            }
            if self.paint_pinned(brush, row, &columns, borders) {
                continue;
            }
            let inside = body.as_ref().filter(|(body, ..)| {
                usize::from(body.x) <= columns.start && columns.end <= usize::from(body.right())
            });
            if only_body && inside.is_none() {
                continue;
            }
            let prose = row.prose.filter(|_| {
                flow.as_ref()
                    .is_some_and(|f| columns.start <= f.start && f.end <= columns.end)
            });
            let borders = borders.outside(prose.and(flow.as_ref()));
            self.paint_piece(brush, (row, &mut looks), (&columns, borders), prose, inside);
        }
        self.cuts = cuts;
    }

    /// Paint the `columns` of `row` with the `prose` that flows in them,
    /// their fills run on to the lines of the `borders` beside them,
    /// raised and cut as the sliding body they are `inside` is, and the
    /// status line sliding through them. `looks` are the row's, made the
    /// first time a piece is drawn rather than taken from the cache.
    fn paint_piece(
        &mut self,
        brush: &mut Brush<'_>,
        (row, looks): (&Painted<'_>, &mut Option<Vec<brush::Look>>),
        (columns, borders): (&Range<usize>, Borders),
        prose: Option<&ProseRow>,
        inside: Option<&Sliding>,
    ) {
        let cells = row.cells;
        let slide = text_slide(row.slides, row.y, columns).filter(|_| inside.is_none());
        let blanked = slide.map(|slide| blank_span(cells, slide));
        let drawn = blanked.as_deref().unwrap_or(cells);
        let quads = self.rows.row(
            columns.start,
            &drawn[columns.clone()],
            prose,
            &row.content,
            |out| {
                let looks = looks.get_or_insert_with(|| brush.looks(cells));
                brush.piece(
                    out,
                    &Row {
                        cells: drawn,
                        looks,
                    },
                    columns.clone(),
                    prose,
                    &row.content,
                );
            },
        );
        let (top, clip) = match inside {
            Some((_, by, clip)) => (row.top - by, Some(clip.clone())),
            None => (row.top, None),
        };
        match clip.clone() {
            Some(clip) => self.frame.extend_clipped(quads, top, clip),
            None => self.frame.extend_lowered(quads, top),
        }
        self.paint_bleed(brush, (drawn, cells), (columns, borders), (top, clip));
        if let Some(slide) = slide.filter(|slide| columns.start <= usize::from(slide.x)) {
            self.paint_slide(brush, cells, slide, row.top);
        }
    }

    /// The two lines of `slide` moving through the row whose top is `top`
    /// and that is a cell of `brush` tall, cut to that row. The row's own
    /// cells hold the new line, left blank under the swipe.
    #[allow(clippy::cast_possible_truncation)]
    fn paint_slide(&mut self, brush: &mut Brush<'_>, cells: &[Cell], slide: &TextSlide, top: i32) {
        self.scratch.clear();
        brush.slide_line(&mut self.scratch, cells, slide);
        let height = brush.metrics.cell.height.round() as i32;
        self.frame
            .extend_clipped(&self.scratch, top, top..top + height);
    }
}

/// The status line sliding through `columns` of screen row `y`.
fn text_slide<'a>(
    slides: &'a [TextSlide],
    y: u16,
    columns: &Range<usize>,
) -> Option<&'a TextSlide> {
    slides.iter().find(|slide| {
        slide.y == y
            && columns.start < usize::from(slide.x.saturating_add(slide.width))
            && usize::from(slide.x) < columns.end
    })
}

/// `cells` with the sliding line's columns blank, so its resting glyphs
/// are not drawn under the swipe.
fn blank_span(cells: &[Cell], slide: &TextSlide) -> Vec<Cell> {
    let mut blank = cells.to_vec();
    let start = usize::from(slide.x).min(blank.len());
    let end = (start + usize::from(slide.width)).min(blank.len());
    for cell in &mut blank[start..end] {
        cell.set_symbol(" ");
    }
    blank
}

/// A sliding body: its cells, how many pixels up it is drawn, and the
/// pixel rows it is cut to.
type Sliding = (Rect, i32, Range<i32>);

/// A row of cells to paint.
struct Painted<'a> {
    cells: &'a [Cell],
    prose: Option<&'a ProseRow>,
    /// Content-face columns on this row
    content: Vec<Range<usize>>,
    /// Its top on the window, in pixels
    top: i32,
    /// Its screen row
    y: u16,
    /// The lists drawn at their taller pitch
    bands: &'a [ListBand],
    /// The lists drawn from their views
    lists: &'a [PanelList],
    /// Status lines sliding through this frame
    slides: &'a [TextSlide],
    /// The grid's cells, for the borders above and below a list band
    grid: &'a [Cell],
}

#[cfg(test)]
mod tests;
