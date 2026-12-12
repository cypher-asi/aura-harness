//! Painting rows of cells: their looks, backgrounds, glyphs and prose.

mod buttons;
mod caret;
mod content;
mod glyphs;
mod prose;
mod selected;

use crate::geom::{rgba, Color, Point};
use crate::grid::{self, Metrics, Palette};
use crate::scene::Layers;
use crate::text::{Align, Face, Family, Label, Shaping, TextSystem};
use crate::theme;
pub(super) use crate::zui_paint::solid;
use crate::zui_paint::{self, cells::Shimmer};
use aura_ui_terminal::{CellRun, ProseRow, RunKind};
use glyphs::sweep_span;
use ratatui::buffer::{Cell, CellDiffOption};
use ratatui::layout::Rect;
use ratatui::style::Modifier;
pub(super) use selected::room_after;
use selected::{grid_content, under_selection};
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
    /// The cell is part of a held shimmer (a [`RunKind::Shimmer`] run):
    /// `hi` is the band's highlight.
    pub(super) sweep: bool,
    pub(super) hi: Color,
    /// This cell's index in the shimmer, and how long the shimmer is.
    pub(super) sweep_at: Option<(u16, u16)>,
    /// A row's one-column icon glyph, centred across the two-cell icon
    /// column it starts ([`RunKind::CentredIcon`]), as the icons there
    /// are drawn
    pub(super) centred: bool,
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
            sweep: false,
            hi: fg,
            sweep_at: None,
            centred: false,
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

/// The runs of `runs` on screen row `y` that change how its cells look:
/// centred icons and held shimmers.
pub(super) fn marks_on(runs: &[CellRun], y: usize) -> Vec<CellRun> {
    let y = u16::try_from(y).unwrap_or(u16::MAX);
    runs.iter()
        .filter(|run| run.y == y && run.kind != RunKind::Content)
        .copied()
        .collect()
}

/// The content-face columns on screen row `y`.
pub(super) fn content_columns(runs: &[CellRun], y: usize) -> Vec<Range<usize>> {
    let y = u16::try_from(y).unwrap_or(u16::MAX);
    runs.iter()
        .filter(|run| run.y == y && run.kind == RunKind::Content)
        .map(|run| usize::from(run.x)..usize::from(run.x.saturating_add(run.width)))
        .collect()
}

/// Whether `col` is inside a content-face run.
fn is_content(col: usize, content: &[Range<usize>]) -> bool {
    content.iter().any(|run| run.contains(&col))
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

/// Whether `cell` holds a popup card's corner, which paints its own
/// background.
fn is_popup_corner(cell: &Cell) -> bool {
    let mut chars = cell.symbol().chars();
    matches!(
        (chars.next(), chars.next()),
        (Some(c), None) if crate::shapes::popup_corner(c).is_some()
    )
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
}

impl Brush<'_> {
    pub(super) fn looks(&self, cells: &[Cell]) -> Vec<Look> {
        cells.iter().map(|c| Look::of(c, self.palette)).collect()
    }

    /// [`Self::looks`] with `marks`, the row's runs from [`marks_on`]:
    /// a centred icon's cells centred, a held shimmer's lit by its band.
    /// A selected cell of a shimmer sweeps in its own ink, the
    /// selection's, so its glyph stays dark on the accent as the band
    /// passes.
    pub(super) fn marked_looks(&self, cells: &[Cell], marks: &[CellRun]) -> Vec<Look> {
        let mut looks = self.looks(cells);
        for run in marks {
            let columns = usize::from(run.x)..usize::from(run.x.saturating_add(run.width));
            let cells = cells.get(columns.clone()).unwrap_or_default();
            for (look, cell) in looks.get_mut(columns).into_iter().flatten().zip(cells) {
                match run.kind {
                    RunKind::CentredIcon => look.centred = true,
                    RunKind::Shimmer { hi } => {
                        look.sweep = true;
                        look.hi = if selected::is_selected(cell) {
                            look.fg
                        } else {
                            grid::color(hi, self.palette.fg)
                        };
                    }
                    RunKind::Content => {}
                }
            }
        }
        looks
    }

    /// The `columns` of `row`, with the `prose` that flows inside them and
    /// the `content` runs drawn in the proportional face at the grid's size.
    /// A run whose unselected cells do not share one background stays on
    /// the grid in the monospace face, where its glyphs line up with their
    /// backgrounds. A text selection never moves a run off the
    /// proportional face: it is filled behind the glyphs it took
    /// (`selected`).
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
        let found = buttons::Found::of(row, (&columns, &flow), content, self.palette.bg);
        let hidden = found.hidden(row.looks);
        let marked = row;
        let row = &Row {
            cells: row.cells,
            looks: hidden.as_deref().unwrap_or(row.looks),
        };
        let content = grid_content(row, content, &columns, &flow);
        let grids = [columns.start..flow.start, flow.end..columns.end];
        let unselected = under_selection(row, &content);
        let under = &Row {
            cells: row.cells,
            looks: unselected.as_deref().unwrap_or(row.looks),
        };
        for grid in &grids {
            self.backgrounds(out, under, grid.clone());
        }
        // A text button's fill goes under its glyphs, icons included.
        for button in &found.texts {
            self.text_button(out, button);
        }
        for grid in grids {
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
        for button in &found.icons {
            self.icon_button(out, marked, button);
        }
    }

    /// Backgrounds of `columns`, one rectangle per run of the same color.
    /// A popup card's corner paints its own, cut to its curve, with its
    /// symbol ([`crate::shapes::popup_corner_fill`]).
    pub(super) fn backgrounds(&self, out: &mut Layers, row: &Row<'_>, columns: Range<usize>) {
        let edge = |col: usize| self.x_at(col).round();
        let corner = |col: usize| is_popup_corner(&row.cells[col]);
        let mut start = columns.start;
        while start < columns.end {
            if corner(start) {
                start += 1;
                continue;
            }
            let bg = row.looks[start].bg;
            let end = (start..columns.end)
                .find(|&i| row.looks[i].bg != bg || corner(i))
                .unwrap_or(columns.end);
            self.background(out, bg, edge(start), edge(end));
            start = end;
        }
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
            if cells[col].diff_option == CellDiffOption::Skip
                || look.hidden
                || is_content(col, content)
            {
                col += 1;
                continue;
            }
            if look.centred {
                // Half a cell on, so it sits in the middle of the icon
                // column, under and over the two-cell icons.
                let x = self.x_at(col) + self.metrics.cell.width / 2.0;
                self.symbol(out, symbol, x, &look.at_sweep(looks, col));
                col += 1;
                continue;
            }
            if is_plain(symbol) {
                let end = (col..columns.end)
                    .find(|&i| {
                        looks[i] != look
                            || cells[i].diff_option == CellDiffOption::Skip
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
            solid(&mut out.under, (x0, top, x1 - x0, bottom - top), bg, 0.0);
        }
    }

    pub(super) fn background(&self, out: &mut Layers, bg: Color, x0: f32, x1: f32) {
        if bg != self.palette.bg && x1 > x0 {
            let height = self.metrics.cell.height;
            let corner = f32::from(self.corner);
            solid(&mut out.under, (x0, 0.0, x1 - x0, height), bg, corner);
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
        let shimmer = look.sweep_at.map(|(index, len)| Shimmer {
            index,
            len,
            base: rgba(look.fg),
            hi: rgba(look.hi),
        });
        zui_paint::cells::write(self.text, &mut out.over, (&label, at), shimmer);
    }

    pub(super) fn decorate(&self, out: &mut Layers, look: &Look, x0: f32, x1: f32) {
        let cell = self.metrics.cell;
        let t = theme::underline_thickness(self.metrics.font_size);
        if let Some(color) = look.underline {
            let line = (x0, cell.height - 2.0 * t, x1 - x0, t);
            solid(&mut out.under, line, color, 0.0);
        }
        if look.strike {
            let mid = (cell.height / 2.0).round();
            solid(&mut out.under, (x0, mid, x1 - x0, t), look.fg, 0.0);
        }
    }
}
