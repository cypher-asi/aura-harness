//! Painting rows of cells: their looks, backgrounds, glyphs and prose.

mod glyphs;
mod prose;

use crate::geom::{rgba, Color, Point};
use crate::grid::{self, Metrics, Palette};
use crate::scene::{fill, fill_corners, Layers};
use crate::text::{Align, Face, Family, Label, Shaping, TextSystem};
use crate::theme;
use aura_ui_terminal::animation::SHIMMER_MARK;
use aura_ui_terminal::{ContentRun, ProseRow};
use glyphs::{sweep_span, tag_shimmer};
use ratatui::buffer::Cell;
use ratatui::layout::Rect;
use ratatui::style::Modifier;
use rustc_hash::FxHasher;
use std::hash::{Hash, Hasher};
use std::ops::Range;

/// How one cell is painted, after modifiers are applied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Look {
    pub(super) fg: Color,
    pub(super) bg: Color,
    pub(super) bold: bool,
    pub(super) italic: bool,
    pub(super) underline: Option<Color>,
    pub(super) strike: bool,
    pub(super) hidden: bool,
    /// The cell is part of a held shimmer: `hi` is the band's highlight
    /// and is not painted as a background.
    pub(super) sweep: bool,
    pub(super) hi: Color,
    /// This cell's index in the shimmer, and how long the shimmer is.
    pub(super) sweep_at: Option<(u16, u16)>,
}

impl Look {
    pub(super) fn of(cell: &Cell, palette: Palette) -> Self {
        let m = cell.modifier;
        let mut fg = grid::color(cell.fg, palette.fg);
        let mut bg = grid::color(cell.bg, palette.bg);
        if m.contains(Modifier::REVERSED) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if m.contains(Modifier::DIM) {
            fg = fg.mix(bg, 0.45);
        }
        // A held shimmer stores its highlight as the background, and says
        // so in its underline color. The background is the mark, not a
        // fill.
        let sweep = cell.underline_color == SHIMMER_MARK;
        let hi = if sweep {
            grid::color(cell.bg, palette.fg)
        } else {
            fg
        };
        if sweep {
            bg = palette.bg;
        }
        let underline = m
            .contains(Modifier::UNDERLINED)
            .then(|| grid::color(cell.underline_color, fg));
        Self {
            fg,
            bg,
            bold: m.contains(Modifier::BOLD),
            italic: m.contains(Modifier::ITALIC),
            underline,
            strike: m.contains(Modifier::CROSSED_OUT),
            hidden: m.contains(Modifier::HIDDEN),
            sweep,
            hi,
            sweep_at: None,
        }
    }

    /// Note where `col` sits in a held shimmer, when it is part of one.
    fn at_sweep(mut self, looks: &[Self], col: usize) -> Self {
        self.sweep_at = sweep_span(looks, col);
        self
    }

    pub(super) const fn face(&self, family: Family) -> Face {
        Face {
            family,
            bold: self.bold,
            italic: self.italic,
        }
    }
}

/// The prose on screen row `y`, if it holds any.
pub(super) fn prose_at(prose: &[ProseRow], y: usize) -> Option<&ProseRow> {
    prose.iter().find(|p| usize::from(p.y) == y)
}

/// The content-face columns on screen row `y`.
pub(super) fn content_columns(runs: &[ContentRun], y: usize) -> Vec<Range<usize>> {
    let y = u16::try_from(y).unwrap_or(u16::MAX);
    runs.iter()
        .filter(|run| run.y == y)
        .map(|run| usize::from(run.x)..usize::from(run.x.saturating_add(run.width)))
        .collect()
}

/// Whether `col` is inside a content-face run.
fn is_content(col: usize, content: &[Range<usize>]) -> bool {
    content.iter().any(|run| run.contains(&col))
}

/// The column the text of a content `run` of `row` may reach: on over
/// the blanks after it that share its background, before `limit`, short
/// of the last of them, so it keeps a cell's gap to what follows.
pub(super) fn room_after(row: &Row<'_>, run: &Range<usize>, limit: usize) -> usize {
    let bg = row.looks[run.start].bg;
    let blanks = (run.end..limit)
        .take_while(|&col| {
            let cell = &row.cells[col];
            !cell.skip && cell.symbol().trim().is_empty() && row.looks[col].bg == bg
        })
        .count();
    run.end + blanks.saturating_sub(1)
}

/// The columns of a row of `len` cells that `prose` flows in, after its
/// indent.
pub(super) fn prose_columns(prose: &ProseRow, len: usize) -> Range<usize> {
    let start = usize::from(prose.x + prose.indent).min(len);
    start..usize::from(prose.x + prose.width).clamp(start, len)
}

/// The columns where screen row `y` of `len` cells is cut into pieces,
/// first and last included: each side of the borders of the panels it
/// crosses and the edges of a sliding `body`, except inside the prose
/// `flow`, which is one run.
pub(super) fn cut(
    cuts: &mut Vec<usize>,
    (panes, body): (&[Rect], Option<Rect>),
    y: u16,
    len: usize,
    flow: Option<&Range<usize>>,
) {
    cuts.clear();
    cuts.push(0);
    for pane in panes.iter().filter(|p| p.y <= y && y < p.bottom()) {
        let (left, right) = (usize::from(pane.x), usize::from(pane.right()));
        cuts.extend([left, left + 1, right.saturating_sub(1), right]);
    }
    if let Some(body) = body {
        cuts.extend([usize::from(body.x), usize::from(body.right())]);
    }
    cuts.push(len);
    cuts.retain(|&c| c <= len && !flow.is_some_and(|f| f.start < c && c < f.end));
    cuts.sort_unstable();
    cuts.dedup();
}

/// One printable ASCII character, which every monospace font has at the
/// cell's advance.
pub(super) fn is_plain(symbol: &str) -> bool {
    let bytes = symbol.as_bytes();
    bytes.len() == 1 && (0x20..0x7f).contains(&bytes[0])
}

/// One row of the screen as it is painted.
pub(super) struct Row<'a> {
    pub(super) cells: &'a [Cell],
    pub(super) looks: &'a [Look],
}

/// Paints rows, each with its top at 0.
pub(super) struct Brush<'a> {
    pub(super) text: &'a mut TextSystem,
    pub(super) metrics: Metrics,
    pub(super) palette: Palette,
    /// Left edge of the grid, in pixels
    pub(super) origin: f32,
    /// Corner radius of a row's background, in pixels. `0` is square.
    pub(super) corner: u8,
    /// Background of the row above this one, one entry per cell. Empty
    /// when there is none. A fill that continues there does not round
    /// that edge.
    pub(super) above: &'a [Color],
    /// Background of the row below, the same way
    pub(super) below: &'a [Color],
    /// The fill runs on to a border on this side, so that side stays
    /// square and meets the line
    pub(super) square_left: bool,
    pub(super) square_right: bool,
}

impl Brush<'_> {
    pub(super) fn looks(&self, cells: &[Cell]) -> Vec<Look> {
        cells.iter().map(|c| Look::of(c, self.palette)).collect()
    }

    /// The `columns` of `row`, with the `prose` that flows inside them and
    /// the `content` runs drawn in the proportional face at the grid's size.
    /// A run whose cells do not share one background, such as one partly
    /// under a text selection, stays on the grid in the monospace face,
    /// where its glyphs line up with their backgrounds.
    pub(super) fn piece(
        &mut self,
        out: &mut Layers,
        row: &Row<'_>,
        columns: Range<usize>,
        prose: Option<&ProseRow>,
        content: &[Range<usize>],
    ) {
        let flow = prose.map_or(columns.end..columns.end, |p| {
            prose_columns(p, row.cells.len())
        });
        let content: Vec<Range<usize>> = content
            .iter()
            .filter_map(|run| {
                let start = run.start.max(columns.start);
                let end = run.end.min(columns.end);
                (start < end && (flow.end <= start || end <= flow.start)).then_some(start..end)
            })
            .filter(|run| {
                let bg = row.looks[run.start].bg;
                row.looks[run.clone()].iter().all(|look| look.bg == bg)
            })
            .collect();
        for grid in [columns.start..flow.start, flow.end..columns.end] {
            self.backgrounds(out, row, grid.clone());
            self.cells(out, row, grid, &content);
        }
        for run in content {
            let limit = if run.end <= flow.start {
                flow.start
            } else {
                columns.end
            };
            let room = room_after(row, &run, limit);
            self.content_run(out, row, run, room);
        }
        if let Some(prose) = prose {
            self.prose(out, row, flow, &prose.code);
        }
    }

    /// Backgrounds of `columns`, one rectangle per run of the same color.
    /// A rounded run leaves square the corners that meet a border or the
    /// same fill on the row above or below, so the screen background does
    /// not show through as a dot.
    pub(super) fn backgrounds(&self, out: &mut Layers, row: &Row<'_>, columns: Range<usize>) {
        let edge = |col: usize| self.x_at(col).round();
        let mut start = columns.start;
        while start < columns.end {
            let bg = row.looks[start].bg;
            let end = (start..columns.end)
                .find(|&i| row.looks[i].bg != bg)
                .unwrap_or(columns.end);
            let (radius, mask) = self.run_corners(bg, start..end, &columns);
            self.paint_bg(out, bg, edge(start), edge(end), radius, mask);
            start = end;
        }
    }

    /// Radius and corner mask for a fill of `bg` over `run`, inside the
    /// piece `columns`. `(0, 0)` is square.
    fn run_corners(&self, bg: Color, run: Range<usize>, columns: &Range<usize>) -> (u8, u8) {
        if self.corner == 0 {
            return (0, 0);
        }
        let square_left = run.start == columns.start && self.square_left;
        let square_right = run.end == columns.end && self.square_right;
        let round_top = !same_fill(self.above, bg, &run);
        let round_bottom = !same_fill(self.below, bg, &run);
        corner_mask(
            self.corner,
            (square_left, square_right),
            (round_top, round_bottom),
        )
    }

    /// What else a rounded piece's backgrounds depend on, besides its
    /// cells. `0` when the radius is 0 or both sides are square, so the
    /// quads do not change with the rows around them.
    pub(super) fn fill_stamp(&self, columns: &Range<usize>) -> u64 {
        if self.corner == 0 || (self.square_left && self.square_right) {
            return 0;
        }
        let mut hasher = FxHasher::default();
        (self.square_left, self.square_right).hash(&mut hasher);
        hash_fills(&mut hasher, self.above, columns);
        hash_fills(&mut hasher, self.below, columns);
        hasher.finish()
    }

    /// Foreground of `columns`: runs of plain ASCII share one shaped run;
    /// anything else is a built-in shape or a single centered glyph.
    /// Columns in `content` are left for [`Self::content_run`].
    pub(super) fn cells(
        &mut self,
        out: &mut Layers,
        row: &Row<'_>,
        columns: Range<usize>,
        content: &[Range<usize>],
    ) {
        let (cells, looks) = (row.cells, row.looks);
        let mut col = columns.start;
        while col < columns.end {
            let look = looks[col];
            let symbol = cells[col].symbol();
            if cells[col].skip || look.hidden || is_content(col, content) {
                col += 1;
                continue;
            }
            if is_plain(symbol) {
                let end = (col..columns.end)
                    .find(|&i| {
                        looks[i] != look
                            || cells[i].skip
                            || is_content(i, content)
                            || !is_plain(cells[i].symbol())
                    })
                    .unwrap_or(columns.end);
                let look = look.at_sweep(looks, col);
                let run: String = cells[col..end].iter().map(Cell::symbol).collect();
                let x = self.x_at(col);
                let face = (
                    look.face(Family::Mono),
                    self.metrics.font_size,
                    Shaping::Basic,
                );
                self.run(out, &run, Point::new(x, 0.0), &look, face);
                self.decorate(out, &look, x, self.x_at(end));
                col = end;
                continue;
            }
            let look = look.at_sweep(looks, col);
            self.symbol(out, symbol, self.x_at(col), &look);
            col += 1;
        }
    }

    pub(super) fn x_at(&self, col: usize) -> f32 {
        self.origin + col as f32 * self.metrics.cell.width
    }

    /// Where `text` in `face` at `size` has its baseline on a row, in
    /// whole pixels down from the row's top, as [`Self::write`] puts it.
    pub(super) fn baseline(&mut self, text: &str, face: Face, size: f32) -> f32 {
        let line_height = self.metrics.cell.height;
        let run = self
            .text
            .shape(text, face, size, line_height, Shaping::Advanced);
        run.baseline.round()
    }

    /// The background of inline code from `x0` to `x1` on a row whose
    /// text sits on `baseline`: from a little above the code's tallest
    /// glyphs to a little below its descenders, inside the row, so the
    /// code of rows one under another stays apart and the row reads no
    /// taller than the plain ones.
    pub(super) fn chip(&self, out: &mut Layers, bg: Color, (x0, x1): (f32, f32), baseline: f32) {
        let (above, below) = theme::code_reach(self.metrics.font_size);
        let top = (baseline - above).round().max(0.0);
        let bottom = (baseline + below).round().min(self.metrics.cell.height);
        if bg != self.palette.bg && x1 > x0 && bottom > top {
            fill(&mut out.under, x0, top, x1 - x0, bottom - top, bg);
        }
    }

    pub(super) fn background(&self, out: &mut Layers, bg: Color, x0: f32, x1: f32) {
        self.paint_bg(out, bg, x0, x1, self.corner, 0);
    }

    /// The background from `x0` to `x1` with square corners.
    pub(super) fn paint_square(&self, out: &mut Layers, bg: Color, x0: f32, x1: f32) {
        self.paint_bg(out, bg, x0, x1, 0, 0);
    }

    /// The background from `x0` to `x1`, corners rounded to `radius` as
    /// `mask` says. A radius of 0 is square.
    fn paint_bg(&self, out: &mut Layers, bg: Color, x0: f32, x1: f32, radius: u8, mask: u8) {
        if bg != self.palette.bg && x1 > x0 {
            fill_corners(
                &mut out.under,
                x0,
                0.0,
                x1 - x0,
                self.metrics.cell.height,
                bg,
                (radius, mask),
            );
        }
    }

    /// A run of text from `at`, unless it is only spaces.
    pub(super) fn run(
        &mut self,
        out: &mut Layers,
        run: &str,
        at: Point,
        look: &Look,
        face: (Face, f32, Shaping),
    ) {
        let text = run.trim_end();
        if !text.is_empty() {
            self.write(out, text, at, look, face, Align::Left);
        }
    }

    pub(super) fn write(
        &mut self,
        out: &mut Layers,
        content: &str,
        at: Point,
        look: &Look,
        (face, size, shaping): (Face, f32, Shaping),
        align: Align,
    ) {
        let label = Label {
            text: content,
            face,
            size,
            line_height: self.metrics.cell.height,
            shaping,
            align,
            middle: false,
            color: rgba(look.fg),
            on_row: true,
        };
        let start = out.over.len();
        self.text.write(&mut out.over, &label, at);
        if let Some((index, len)) = look.sweep_at {
            tag_shimmer(&mut out.over[start..], content, index, len, look);
        }
    }

    pub(super) fn decorate(&self, out: &mut Layers, look: &Look, x0: f32, x1: f32) {
        let cell = self.metrics.cell;
        let t = (self.metrics.font_size / 14.0).round().max(1.0);
        if let Some(color) = look.underline {
            fill(&mut out.under, x0, cell.height - 2.0 * t, x1 - x0, t, color);
        }
        if look.strike {
            let mid = (cell.height / 2.0).round();
            fill(&mut out.under, x0, mid, x1 - x0, t, look.fg);
        }
    }
}

/// Whether `neighbor` holds `bg` across every column of `run`.
fn same_fill(neighbor: &[Color], bg: Color, run: &Range<usize>) -> bool {
    neighbor
        .get(run.clone())
        .is_some_and(|row| row.iter().all(|color| *color == bg))
}

/// Radius and corner mask for a fill of radius `corner`. A side in
/// `square` meets a border. An end in `round` does not continue onto the
/// next row. `(0, 0)` is square; a mask of 0 with a radius rounds every
/// corner.
fn corner_mask(corner: u8, (left, right): (bool, bool), (top, bottom): (bool, bool)) -> (u8, u8) {
    let mut mask = 0u8;
    if top && !left {
        mask |= 0b0001;
    }
    if top && !right {
        mask |= 0b0010;
    }
    if bottom && !left {
        mask |= 0b0100;
    }
    if bottom && !right {
        mask |= 0b1000;
    }
    if mask == 0 {
        (0, 0)
    } else if mask == 0b1111 {
        (corner, 0)
    } else {
        (corner, mask)
    }
}

/// Hash the fills of `columns`, so a piece's cache key changes when the
/// rows around it do.
fn hash_fills(hasher: &mut FxHasher, fills: &[Color], columns: &Range<usize>) {
    let Some(fills) = fills.get(columns.clone()) else {
        0usize.hash(hasher);
        return;
    };
    fills.len().hash(hasher);
    for fill in fills {
        rgba(*fill).hash(hasher);
    }
}
