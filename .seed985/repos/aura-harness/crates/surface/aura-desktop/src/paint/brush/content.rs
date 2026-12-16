//! Content-face runs: a panel item's words on the grid, drawn in the
//! proportional face at the grid's size; and the ink segments they and
//! prose rows are set as.
//!
//! A run is shaped once per face, whatever colors its cells have, and
//! each glyph then takes the color of the cell it came from. Shaped piece
//! by piece of one color, a line loses the kerning across the pieces and
//! rounds each piece's width on its own, so a shimmer sweeping a label
//! would move the label's glyphs, and everything after it, from frame to
//! frame, and so would a text selection's edge moving through a word.
//!
//! A look's background is filled behind its glyphs, from where its text
//! starts to where the next look's does: the selected text of a content
//! run (the grid fills the rest of the run on its cells, see `selected`),
//! every look of a prose row.

use super::selected::is_selected;
use super::{Brush, Look, Row};
use crate::geom::{rgba, Point};
use crate::scene::{Layers, Motion, Quad};
use crate::text::{Align, Face, Family, Label, Shaping};
use ratatui::buffer::CellDiffOption;
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

/// How a segment's text moves along its cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Advance {
    /// By each symbol's width, the cells a wide glyph covers holding
    /// blanks of their own: a panel item's words
    ByWidth,
    /// A cell at a time, a cell holding one or several characters: prose
    ByCell,
}

/// Whose backgrounds a segment fills behind its glyphs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Backdrop {
    /// Only selected text's: the grid fills the rest on its cells
    Selected,
    /// Every look's: prose, whose cells the grid leaves alone
    Every,
}

/// How a segment is set: its size, how it moves along its cells, and
/// which backgrounds it fills.
#[derive(Debug, Clone, Copy)]
pub(super) struct Setting {
    pub(super) size: f32,
    pub(super) advance: Advance,
    pub(super) backdrop: Backdrop,
}

/// Where one look starts in a segment's text.
struct Ink {
    /// Byte of the segment's text it starts at
    start: usize,
    /// The look of its cells, with where it sits in a held shimmer
    look: Look,
    /// Its cells are selected text
    selected: bool,
}

/// Cells of a row that share a face, as one string, and the looks along
/// it.
pub(super) struct Segment {
    text: String,
    face: Face,
    setting: Setting,
    /// In the order they start, the first at byte 0
    inks: Vec<Ink>,
    /// The column after its last cell
    pub(super) end: usize,
}

impl Segment {
    /// The cells of `row` from `col`, before `limit`, that are set in the
    /// face of the cell at `col`.
    pub(super) fn at(row: &Row<'_>, col: usize, limit: usize, setting: Setting) -> Self {
        let (cells, looks) = (row.cells, row.looks);
        let face = looks[col].face(Family::Sans);
        let mut segment = Self {
            text: String::new(),
            face,
            setting,
            inks: Vec::new(),
            end: col,
        };
        let mut current = None;
        while segment.end < limit
            && cells[segment.end].diff_option != CellDiffOption::Skip
            && looks[segment.end].face(Family::Sans) == face
        {
            let at = segment.end;
            let selected = is_selected(&cells[at]);
            if current != Some((looks[at], selected)) {
                current = Some((looks[at], selected));
                segment.inks.push(Ink {
                    start: segment.text.len(),
                    look: looks[at].at_sweep(looks, at),
                    selected,
                });
            }
            let symbol = cells[at].symbol();
            segment.text.push_str(symbol);
            segment.end += match setting.advance {
                Advance::ByWidth => symbol.width().max(1),
                Advance::ByCell => 1,
            };
        }
        segment
    }

    /// `quad`, the glyph that starts at byte `at`, in its ink's color and
    /// moving with its shimmer; `None` when its ink is not shown.
    fn inked(&self, mut quad: Quad, at: usize) -> Option<Quad> {
        let ink = self.inks.iter().take_while(|ink| ink.start <= at).last()?;
        let look = &ink.look;
        quad.color = rgba(look.fg);
        if look.hidden || quad.color[3] == 0 {
            return None;
        }
        if let Some((index, len)) = look.sweep_at {
            let offset = self
                .text
                .get(ink.start..at)
                .map_or(0, |s| s.chars().count());
            quad.motion = Motion::Shimmer {
                index: index.saturating_add(u16::try_from(offset).unwrap_or(u16::MAX)),
                len,
                base: quad.color,
                hi: rgba(look.hi),
            };
        }
        Some(quad)
    }

    /// Whether `ink`'s background is filled behind its glyphs.
    const fn fills(&self, ink: &Ink) -> bool {
        match self.setting.backdrop {
            Backdrop::Selected => ink.selected,
            Backdrop::Every => true,
        }
    }
}

impl Brush<'_> {
    /// A content-face run, left-aligned in the cells it already occupies,
    /// at the grid's font size: one shaped piece of text per face, each
    /// glyph in its own cell's color, with each look's decorations.
    /// Proportional glyphs are mostly narrower than the cells, so the
    /// line does not reflow and the columns beside it stay; text that
    /// measures wider, such as capitals, runs on up to column `room` and
    /// is cut there with `…`. Selected text is filled behind its glyphs;
    /// a selection that runs on to the run's end reaches its last cell,
    /// to meet the selection in the cells after it.
    pub(super) fn content_run(
        &mut self,
        out: &mut Layers,
        row: &Row<'_>,
        columns: Range<usize>,
        room: usize,
    ) {
        let setting = Setting {
            size: self.metrics.font_size,
            advance: Advance::ByWidth,
            backdrop: Backdrop::Selected,
        };
        let right = self.x_at(room);
        let mut x = self.x_at(columns.start);
        let mut col = columns.start;
        while col < columns.end {
            if row.cells[col].diff_option == CellDiffOption::Skip {
                col += 1;
                continue;
            }
            let mut segment = Segment::at(row, col, columns.end, setting);
            let mut width = self
                .text
                .run_width(&segment.text, segment.face, setting.size);
            let cut = width > right - x;
            if cut {
                (segment.text, width) =
                    self.ellipsized(&segment.text, segment.face, setting.size, right - x);
                if width > right - x {
                    return;
                }
            }
            let reach = if cut || segment.end < columns.end {
                x + width
            } else {
                self.x_at(columns.end).max(x + width)
            };
            self.set(out, &segment, x, (x + width, reach));
            if cut {
                return;
            }
            x += width;
            col = segment.end;
        }
    }

    /// `segment` set from `x`, its text ending at `x1`: the backgrounds
    /// it fills, the last running on to `reach`, its glyphs, and each
    /// look's decorations.
    pub(super) fn set(
        &mut self,
        out: &mut Layers,
        segment: &Segment,
        x: f32,
        (x1, reach): (f32, f32),
    ) {
        self.ink_backgrounds(out, segment, x, reach);
        self.glyphs(out, segment, x);
        self.decorate_inks(out, segment, (x, x1));
    }

    /// The backgrounds of the inks `segment` fills, set from `x0`: each
    /// from where its text starts to where the next one's does, the last
    /// to `reach`.
    fn ink_backgrounds(&mut self, out: &mut Layers, segment: &Segment, x0: f32, reach: f32) {
        for (i, ink) in segment.inks.iter().enumerate() {
            if !segment.fills(ink) {
                continue;
            }
            let from = x0 + self.prefix_width(segment, ink.start);
            let to = segment
                .inks
                .get(i + 1)
                .map_or(reach, |next| x0 + self.prefix_width(segment, next.start))
                .min(reach);
            self.background(out, ink.look.bg, from.round(), to.round());
        }
    }

    /// The glyphs of `segment` from `x`, shaped as one run.
    fn glyphs(&mut self, out: &mut Layers, segment: &Segment, x: f32) {
        let shown = segment.text.trim_end();
        if shown.is_empty() {
            return;
        }
        let label = Label {
            text: shown,
            face: segment.face,
            size: segment.setting.size,
            line_height: self.metrics.cell.height,
            shaping: Shaping::Advanced,
            align: Align::Left,
            middle: false,
            // Each glyph takes its ink's color instead.
            color: [255; 4],
            on_row: true,
        };
        self.text
            .write_each(&label, Point::new(x, 0.0), |quad, at| {
                out.over.extend(segment.inked(quad, at));
            });
    }

    /// Each ink's underline and strike, from where its text starts in
    /// `segment`, set from `x`, to where the next one's starts, or `x1`.
    fn decorate_inks(&mut self, out: &mut Layers, segment: &Segment, (x0, x1): (f32, f32)) {
        for (i, ink) in segment.inks.iter().enumerate() {
            if ink.look.underline.is_none() && !ink.look.strike {
                continue;
            }
            let from = x0 + self.prefix_width(segment, ink.start);
            let to = segment
                .inks
                .get(i + 1)
                .map_or(x1, |next| x0 + self.prefix_width(segment, next.start))
                .min(x1);
            if to > from {
                self.decorate(out, &ink.look, from, to);
            }
        }
    }

    /// How wide the text of `segment` before byte `at` measures; all of
    /// it when `at` is past its end, as after an ellipsis.
    fn prefix_width(&mut self, segment: &Segment, at: usize) -> f32 {
        let prefix = segment.text.get(..at).unwrap_or(&segment.text);
        self.text
            .run_width(prefix, segment.face, segment.setting.size)
    }

    /// The longest start of `text` that is no wider than `room` with `…`
    /// after it, and how wide it measures.
    fn ellipsized(&mut self, text: &str, face: Face, size: f32, room: f32) -> (String, f32) {
        let chars: Vec<char> = text.chars().collect();
        let mut measure = |keep: usize| {
            let mut cut: String = chars[..keep].iter().collect();
            cut.truncate(cut.trim_end().len());
            cut.push('…');
            let width = self.text.run_width(&cut, face, size);
            (cut, width)
        };
        let (mut fits, mut over) = (0, chars.len());
        while fits < over {
            let keep = (fits + over).div_ceil(2);
            if measure(keep).1 <= room {
                fits = keep;
            } else {
                over = keep - 1;
            }
        }
        measure(fits)
    }

    /// How wide `segment`'s text measures.
    pub(super) fn segment_width(&mut self, segment: &Segment) -> f32 {
        self.text
            .run_width(&segment.text, segment.face, segment.setting.size)
    }
}
