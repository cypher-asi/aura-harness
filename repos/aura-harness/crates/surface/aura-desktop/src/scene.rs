//! Cache for rows produced by the local terminal adapter.
use aura_ui_terminal::{CellRun, ProseRow};
pub use aura_ui_wgpu::scene::*;
use ratatui::buffer::Cell;
use rustc_hash::{FxHashMap, FxHasher};
use std::collections::hash_map::Entry;
use std::hash::{Hash, Hasher};
use std::ops::Range;
/// The parts of a prose row its quads depend on: everything but where on
/// the screen the row is.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Flow {
    x: u16,
    width: u16,
    indent: u16,
    code: Vec<Range<u16>>,
}

impl Flow {
    fn of(prose: &ProseRow) -> Self {
        Self {
            x: prose.x,
            width: prose.width,
            indent: prose.indent,
            code: prose.code.clone(),
        }
    }

    fn is(&self, prose: &ProseRow) -> bool {
        (self.x, self.width, self.indent) == (prose.x, prose.width, prose.indent)
            && self.code == prose.code
    }
}

struct CachedRow {
    /// The column the piece starts at
    start: usize,
    cells: Vec<Cell>,
    flow: Option<Flow>,
    /// Content-face columns of the screen row, cut to the piece
    content: Vec<Range<usize>>,
    /// The row's centred icons and held shimmers
    marks: Vec<CellRun>,
    /// With the row's top at 0
    quads: Layers,
    /// The frame that last drew the row
    used: u64,
}

impl CachedRow {
    fn holds(
        &self,
        start: usize,
        cells: &[Cell],
        prose: Option<&ProseRow>,
        (content, marks): (&[Range<usize>], &[CellRun]),
    ) -> bool {
        let same_flow = match (&self.flow, prose) {
            (None, None) => true,
            (Some(flow), Some(prose)) => flow.is(prose),
            _ => false,
        };
        same_flow
            && self.start == start
            && self.cells == cells
            && self.content == content
            && self.marks == marks
    }
}

/// The quads of pieces of grid rows, by where a piece starts and what it
/// holds. Everything else a piece's quads depend on (the font size, the
/// colors, where the grid starts, the atlas) is the same for every
/// piece, so the owner calls [`Self::clear`] when one of those changes.
pub struct RowCache {
    rows: FxHashMap<u64, CachedRow>,
    frame: u64,
    /// Pieces kept; the ones not drawn for longest go first
    limit: usize,
    built: usize,
}

impl Default for RowCache {
    fn default() -> Self {
        Self::new(4096)
    }
}

impl RowCache {
    pub fn new(limit: usize) -> Self {
        Self {
            rows: FxHashMap::default(),
            frame: 0,
            limit: limit.max(1),
            built: 0,
        }
    }

    /// The quads of a piece of a row from column `start`, holding `cells`
    /// and `prose`, with the row's top at 0: `build` makes them the first
    /// time. `content` is the screen row's content-face columns; only the
    /// ones inside the piece count. `marks` are the row's centred icons
    /// and held shimmers, which change how its cells are painted.
    pub fn row(
        &mut self,
        start: usize,
        cells: &[Cell],
        prose: Option<&ProseRow>,
        (content, marks): (&[Range<usize>], &[CellRun]),
        build: impl FnOnce(&mut Layers),
    ) -> &Layers {
        let end = start + cells.len();
        let content: Vec<Range<usize>> = content
            .iter()
            .map(|run| run.start.max(start)..run.end.min(end))
            .filter(|run| !run.is_empty())
            .collect();
        let content = content.as_slice();
        let mut hasher = FxHasher::default();
        start.hash(&mut hasher);
        cells.hash(&mut hasher);
        content.hash(&mut hasher);
        marks.hash(&mut hasher);
        if let Some(prose) = prose {
            (prose.x, prose.width, prose.indent, &prose.code).hash(&mut hasher);
        }
        let key = hasher.finish();

        let frame = self.frame;
        let row = match self.rows.entry(key) {
            Entry::Occupied(entry) if entry.get().holds(start, cells, prose, (content, marks)) => {
                entry.into_mut()
            }
            entry => {
                let mut quads = Layers::default();
                build(&mut quads);
                self.built += 1;
                entry
                    .insert_entry(CachedRow {
                        start,
                        cells: cells.to_vec(),
                        flow: prose.map(Flow::of),
                        content: content.to_vec(),
                        marks: marks.to_vec(),
                        quads,
                        used: frame,
                    })
                    .into_mut()
            }
        };
        row.used = frame;
        &row.quads
    }

    /// End the frame: forget the rows not drawn for longest when there
    /// are too many, and return how many rows this frame had to build.
    pub fn finish_frame(&mut self) -> usize {
        if self.rows.len() > self.limit {
            let mut used: Vec<u64> = self.rows.values().map(|row| row.used).collect();
            used.sort_unstable();
            // Keep the newer three quarters, and always this frame's rows.
            let keep = (self.limit * 3 / 4).max(1);
            let cutoff = used[used.len() - keep].min(self.frame);
            self.rows.retain(|_, row| row.used >= cutoff);
        }
        self.frame += 1;
        std::mem::take(&mut self.built)
    }

    pub fn clear(&mut self) {
        self.rows.clear();
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.rows.len()
    }
}

#[cfg(test)]
mod tests;
