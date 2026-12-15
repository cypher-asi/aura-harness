//! Room between list items, for a front end that can draw rows taller
//! than its cells.
//!
//! The cell grid has whole rows, so a terminal draws every list row one
//! cell tall. A front end that paints the grid itself (`aura-desktop`)
//! sets a [`ListPitch`]: how tall a cell is and how many pixels more each
//! list *item* gets, one gap per item whatever its rows. Each list then
//! asks for its rows area through [`App::list_rows`] (one row an item) or
//! [`App::list_items`] (several), which cuts the area to the whole items
//! that fit at the taller pitch. The list draws, scrolls and hit-tests
//! those rows as it always does; it simply has fewer of them. The area is
//! recorded as a [`ListBand`] for the front end, which paints the drawn
//! rows so they fill the band and maps the pointer back through them. A
//! side panel's info document is a list of single-line rows here: its
//! section headers and lines are as tall as every list's rows. A strip
//! that is neither, REPO's filters, is recorded as a flat band, its rows a
//! cell tall ([`App::flat_band`]): nothing in it is stretched, but a front
//! end that paints it from its view knows what was drawn over it, as it
//! does over a list. The drawers under the chat record their own bands
//! once drawn ([`dock`]).
//!
//! Invariants:
//! - With the default pitch (no gap), `list_rows` and `list_items` return
//!   their area unchanged and record nothing, nor does `flat_band`, so
//!   a terminal draws exactly as before.
//! - A band's rows below [`ListBand::shown`] are left blank by the list
//!   (apart from its borders). The front end shares the pixels those
//!   rows stand for across the drawn lines, so the list fills the band.
//!   A band that keeps its pitch ([`ListBand::keeps_pitch`]) shares them
//!   as though every row but a leading heading were an item's line, so
//!   where a row is painted depends only on the rows above it; the few
//!   pixels its other headings add run off its foot, which cuts them.
//! - A band keeps a copy of its cells as the panels drew them. Whatever is
//!   drawn over them later (a notice, a dialog) is recorded as covered,
//!   and a front end paints covered cells where the grid has them,
//!   unstretched, on top. Popups (menus, hover cards) are not: they are
//!   lifted off while the bands are covered and painted as a layer of
//!   their own (`app::overlay`).

mod dock;

use super::App;
use ratatui::buffer::{Buffer, Cell, CellDiffOption};
use ratatui::layout::Rect;
use std::ops::Range;

/// How tall a cell is, and how much taller each list item is drawn, in a
/// front end's pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListPitch {
    /// A cell's height
    pub cell: u16,
    /// Pixels each list item gets beyond its rows' cells, shared among
    /// its rows
    pub gap: u16,
}

impl Default for ListPitch {
    fn default() -> Self {
        Self { cell: 1, gap: 0 }
    }
}

impl ListPitch {
    /// Whether list items are drawn taller than their cells.
    #[must_use]
    pub const fn is_tall(self) -> bool {
        self.gap > 0 && self.cell > 0
    }

    /// The height of one row of an item `item_rows` rows tall: its share
    /// of the item's cells and gap, on whole pixels.
    #[must_use]
    pub fn tall(self, item_rows: u16) -> u16 {
        let rows = u32::from(item_rows.max(1));
        let item = rows * u32::from(self.cell) + u32::from(self.gap);
        u16::try_from((item + rows / 2) / rows).unwrap_or(u16::MAX)
    }

    /// Rows of `rows` cells taken by the whole items of `item_rows` rows
    /// that fit at this pitch: at least one item for an area that holds
    /// one at the grid's pitch, and never part of an item.
    #[must_use]
    pub fn fit(self, rows: u16, item_rows: u16) -> u16 {
        let item_rows = item_rows.max(1);
        if !self.is_tall() || rows == 0 {
            return rows;
        }
        let pixels = u32::from(rows) * u32::from(self.cell);
        let item = u32::from(self.tall(item_rows)) * u32::from(item_rows);
        let items = u16::try_from(pixels / item.max(1)).unwrap_or(u16::MAX);
        let fit = items.max(1).saturating_mul(item_rows);
        if fit > rows {
            rows
        } else {
            fit
        }
    }
}

/// A list drawn at the taller pitch this frame, or a strip at the grid's
/// own (a flat band, its rows [`ListPitch::cell`] tall).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListBand {
    /// The grid columns the band covers: its panel's, borders included,
    /// so they stretch with the rows
    pub columns: Range<u16>,
    /// The grid rows the band covers, as the list was given them
    pub rows: Range<u16>,
    /// How many of those rows the list drew in, from the top
    pub shown: u16,
    /// Pixels each of those rows is painted
    pub tall: u16,
    /// Pixels a single-line row is painted: a heading's line and the
    /// pinned row's, whatever the items' lines are
    pub single: u16,
    /// The band's drawn rows, from its top, that hold a heading's title,
    /// in order: drawn [`Self::single`] tall
    pub heads: Vec<u16>,
    /// Pixels the band's first row is painted, unscaled, when it is a
    /// heading's: a single-line row, so the first heading of every
    /// panel lands on the same pixels whatever the rows under it
    pub lead: Option<u16>,
    /// The grid row under the band holds the list's pinned item ("+ New
    /// channel"), drawn [`Self::single`] tall with the band's rows
    pub pinned: bool,
    /// Rows keep their pitch whatever headings come or go under them:
    /// the band is scaled as though its drawn rows, but a leading
    /// heading, were all items' lines, so opening a section never moves
    /// the rows above its header. For a list that keeps every row it
    /// scrolls to inside the band with headings painted taller than
    /// lines, as MEMBERS does by scrolling a whole member per heading.
    pub keeps_pitch: bool,
    /// The band starts under the border row above it, never on its
    /// stroke: the list right under the chat's line (`App::clear_chat_line`)
    pub clears_top: bool,
    /// The band ends over the border row under it, never on its stroke:
    /// a folded drawer under the chat, so its header sits midway
    pub clears_foot: bool,
    /// The band's cells as the panels drew them, row after row
    cells: Vec<Cell>,
    /// Spans drawn over the band later, by grid row
    covered: Vec<(u16, Range<u16>)>,
}

impl ListBand {
    /// A band over grid `columns` and `rows`, the list drawn in the first
    /// `shown` of them, each painted `tall` pixels, with no copy of its
    /// cells yet ([`Self::capture`]).
    #[must_use]
    pub const fn new(columns: Range<u16>, rows: Range<u16>, (shown, tall): (u16, u16)) -> Self {
        Self {
            columns,
            rows,
            shown,
            tall,
            single: tall,
            heads: Vec::new(),
            lead: None,
            pinned: false,
            keeps_pitch: false,
            clears_top: false,
            clears_foot: false,
            cells: Vec::new(),
            covered: Vec::new(),
        }
    }

    /// The grid rows the band keeps a copy of: its own, and the pinned
    /// row under them when it has one.
    #[must_use]
    pub fn kept_rows(&self) -> Range<u16> {
        self.rows.start..self.rows.end.saturating_add(u16::from(self.pinned))
    }

    /// The band's row `y` (a grid row) as the panels drew it, across
    /// [`Self::columns`]; empty before the copy is taken.
    #[must_use]
    pub fn row(&self, y: u16) -> &[Cell] {
        let width = usize::from(self.columns.end - self.columns.start);
        let Some(index) = y.checked_sub(self.rows.start).map(usize::from) else {
            return &[];
        };
        self.cells
            .get(index * width..(index + 1) * width)
            .unwrap_or_default()
    }

    /// The columns of grid row `y` drawn over the band after the panels.
    pub fn covered(&self, y: u16) -> impl Iterator<Item = Range<u16>> + '_ {
        self.covered
            .iter()
            .filter(move |(row, _)| *row == y)
            .map(|(_, columns)| columns.clone())
    }

    /// Whether grid cell (`x`, `y`) was drawn over after the panels.
    #[must_use]
    pub fn is_covered(&self, x: u16, y: u16) -> bool {
        self.covered(y).any(|columns| columns.contains(&x))
    }

    /// Forget the cells of `columns` on `rows`: a hosted panel's rows,
    /// once the view is what a front end paints.
    pub fn blank(&mut self, columns: Range<u16>, rows: Range<u16>) {
        let width = usize::from(self.columns.end.saturating_sub(self.columns.start));
        for y in rows {
            let Some(index) = self.row_index(y) else {
                continue;
            };
            for x in columns.clone() {
                let Some(cell) = self.cell_at(index, width, x) else {
                    continue;
                };
                cell.reset();
                cell.set_diff_option(CellDiffOption::Skip);
            }
        }
    }

    /// `y` as an index into the copied cells, when the band has that row.
    fn row_index(&self, y: u16) -> Option<usize> {
        let index = usize::from(y.checked_sub(self.rows.start)?);
        let kept = self.kept_rows();
        (index < usize::from(kept.end.saturating_sub(kept.start))).then_some(index)
    }

    /// The copied cell at column `x` of row `index`.
    fn cell_at(&mut self, index: usize, width: usize, x: u16) -> Option<&mut Cell> {
        let col = usize::from(x.checked_sub(self.columns.start)?);
        if col >= width {
            return None;
        }
        self.cells.get_mut(index * width + col)
    }

    /// Copy the band's cells from `buffer`, as the panels drew them.
    pub fn capture(&mut self, buffer: &Buffer) {
        self.cells.clear();
        for y in self.kept_rows() {
            for x in self.columns.clone() {
                self.cells
                    .push(buffer.cell((x, y)).cloned().unwrap_or_default());
            }
        }
    }

    /// Record the runs of the band's cells that `buffer` no longer holds
    /// as they were copied.
    pub fn cover(&mut self, buffer: &Buffer) {
        self.covered.clear();
        let width = usize::from(self.columns.end - self.columns.start);
        for (index, y) in self.kept_rows().enumerate() {
            let mut run: Option<u16> = None;
            for (at, x) in self.columns.clone().enumerate() {
                let copied = self.cells.get(index * width + at);
                let changed = buffer.cell((x, y)) != copied;
                match (changed, run) {
                    (true, None) => run = Some(x),
                    (false, Some(start)) => {
                        self.covered.push((y, start..x));
                        run = None;
                    }
                    _ => {}
                }
            }
            if let Some(start) = run {
                self.covered.push((y, start..self.columns.end));
            }
        }
    }

    /// Record `area` as drawn over whatever its cells hold: a notice's
    /// blanks can match the list's, and still hide what the list drew
    /// there.
    pub fn cover_area(&mut self, area: Rect) {
        let start = area.x.max(self.columns.start);
        let end = area.right().min(self.columns.end);
        if start >= end {
            return;
        }
        let kept = self.kept_rows();
        for y in area.y.max(kept.start)..area.bottom().min(kept.end) {
            let (mut from, mut to) = (start, end);
            self.covered.retain(|(row, span)| {
                let meets = *row == y && span.start <= to && from <= span.end;
                if meets {
                    from = from.min(span.start);
                    to = to.max(span.end);
                }
                !meets
            });
            self.covered.push((y, from..to));
        }
        self.covered.sort_by_key(|(y, span)| (*y, span.start));
    }
}

impl App {
    /// Draw single-line lists at `pitch` from the next frame on.
    pub fn set_list_pitch(&mut self, pitch: ListPitch) {
        if self.panels.list_bands.pitch != pitch {
            self.panels.list_bands.pitch = pitch;
            self.request_redraw();
        }
    }

    /// The lists drawn at the taller pitch in the last frame.
    #[must_use]
    pub fn list_bands(&self) -> &[ListBand] {
        &self.panels.list_bands.bands
    }

    /// The rows a single-line list in `panel` draws in, of the `rows` it
    /// was given: as many as fit at the list pitch, from the top. At a
    /// taller pitch the area is recorded as a band.
    pub(crate) fn list_rows(&mut self, panel: Rect, rows: Rect) -> Rect {
        self.list_items(panel, rows, 1)
    }

    /// The rows a list of items `item_rows` rows tall each, in `panel`,
    /// draws in, of the `rows` it was given: the whole items that fit at
    /// the list pitch, from the top. At a taller pitch the area is
    /// recorded as a band.
    pub(crate) fn list_items(&mut self, panel: Rect, rows: Rect, item_rows: u16) -> Rect {
        let pitch = self.panels.list_bands.pitch;
        if !pitch.is_tall() || rows.height == 0 {
            return rows;
        }
        let shown = pitch.fit(rows.height, item_rows);
        self.push_band(panel, rows, (shown, pitch.tall(item_rows)));
        if let Some(band) = self.panels.list_bands.bands.last_mut() {
            band.single = pitch.tall(1);
        }
        Rect {
            height: shown,
            ..rows
        }
    }

    /// The rows of a list led by a one-row head (a search row), in
    /// `panel`: `rows`' first row is the head's, and the list of items
    /// `item_rows` rows tall each draws in the rows returned, the whole
    /// items that fit under the head, which is painted a single-line row
    /// tall. At a taller pitch head and items are one band, the head its
    /// row 0, which leads it once shaped ([`ListBand::lead`]).
    pub(crate) fn list_items_headed(&mut self, panel: Rect, rows: Rect, item_rows: u16) -> Rect {
        let pitch = self.panels.list_bands.pitch;
        let item_rows = item_rows.max(1);
        let under = rows.height.saturating_sub(1);
        let shown = if pitch.is_tall() && under > 0 {
            let pixels = (u32::from(rows.height) * u32::from(pitch.cell))
                .saturating_sub(u32::from(pitch.tall(1)));
            let item = u32::from(pitch.tall(item_rows)) * u32::from(item_rows);
            let items = u16::try_from(pixels / item.max(1)).unwrap_or(u16::MAX);
            items.max(1).saturating_mul(item_rows).min(under)
        } else {
            under
        };
        if pitch.is_tall() && rows.height > 0 {
            self.push_band(panel, rows, (shown + 1, pitch.tall(item_rows)));
            if let Some(band) = self.panels.list_bands.bands.last_mut() {
                band.single = pitch.tall(1);
            }
        }
        Rect {
            y: rows.y + rows.height.min(1),
            height: shown,
            ..rows
        }
    }

    /// Tell the band of the list drawn in `rows` which of its drawn rows
    /// hold a heading's title (`heads`, from its top) and whether the
    /// list's pinned item is on the row right under it (`pinned`), so a
    /// front end draws those a single-line row tall. A band whose first
    /// drawn row is a heading's leads with it ([`ListBand::lead`]), so
    /// the first heading of every panel is painted alike. Without a band,
    /// as in a terminal, nothing changes.
    pub(crate) fn shape_list_band(&mut self, rows: Rect, heads: Vec<u16>, pinned: Option<Rect>) {
        let pitch = self.panels.list_bands.pitch;
        let Some(band) = self.band_of(rows) else {
            return;
        };
        band.heads = heads.into_iter().filter(|&k| k < band.shown).collect();
        band.lead = (band.heads.first() == Some(&0)).then(|| pitch.tall(1));
        band.pinned = pinned.is_some_and(|row| row.height > 0 && row.y == band.rows.end);
    }

    /// Have the band of the list drawn in `rows` keep its pitch
    /// ([`ListBand::keeps_pitch`]). Without a band, as in a terminal,
    /// nothing changes.
    pub(crate) fn keep_list_pitch(&mut self, rows: Rect) {
        if let Some(band) = self.band_of(rows) {
            band.keeps_pitch = true;
        }
    }

    /// This frame's band of the list drawn in `rows`.
    fn band_of(&mut self, rows: Rect) -> Option<&mut ListBand> {
        self.panels
            .list_bands
            .bands
            .iter_mut()
            .find(|band| band.rows.start == rows.y && band.columns.contains(&rows.x))
    }

    /// At a taller pitch, record the `rows` a strip in `panel` that is
    /// neither a list nor a document (REPO's filter strip) draws in as a
    /// flat band, each row [`ListPitch::cell`] pixels as the grid's are, so
    /// a front end that paints it from its view knows what is drawn over
    /// it. Lists and info documents take [`Self::list_rows`] instead.
    pub(crate) fn flat_band(&mut self, panel: Rect, rows: Rect) {
        let pitch = self.panels.list_bands.pitch;
        if pitch.is_tall() && rows.height > 0 {
            self.push_band(panel, rows, (rows.height, pitch.cell));
        }
    }

    /// Record a band over `panel`'s columns and `rows`, the first `shown`
    /// of them drawn in, each `tall` pixels.
    fn push_band(&mut self, panel: Rect, rows: Rect, (shown, tall): (u16, u16)) {
        let left = panel.x.min(rows.x);
        let right = panel.right().max(rows.right());
        self.panels.list_bands.bands.push(ListBand::new(
            left..right,
            rows.y..rows.bottom(),
            (shown, tall),
        ));
    }

    /// Forget last frame's bands, before the panels draw.
    pub(crate) fn clear_list_bands(&mut self) {
        self.panels.list_bands.bands.clear();
    }

    /// Copy each band's cells, right after the panels drew them, then
    /// leave a hosted panel's rows blank: the front end paints the view,
    /// and a menu drawn afterwards is still recorded over the blank.
    pub(crate) fn capture_list_bands(&mut self, buffer: &mut Buffer) {
        for band in &mut self.panels.list_bands.bands {
            band.capture(buffer);
        }
        self.release_hosted(buffer);
    }

    /// Blank the rows a hosted panel handed over, in `buffer` and in the
    /// bands' copies, so the two still agree where nothing is drawn over.
    fn release_hosted(&mut self, buffer: &mut Buffer) {
        if !self.host.panels {
            return;
        }
        let rows: Vec<Rect> = self.host.pane_views.iter().map(|view| view.rows).collect();
        for rows in rows {
            // Before the blanking: the buttons still read what they drew.
            self.release_copy_buttons(rows, buffer);
            blank_rows(buffer, rows);
            let columns = rows.x..rows.right();
            let span = rows.y..rows.bottom();
            for band in &mut self.panels.list_bands.bands {
                band.blank(columns.clone(), span.clone());
            }
        }
    }

    /// Record what was drawn over each band after the panels, the notice
    /// whole.
    pub(crate) fn cover_list_bands(&mut self, buffer: &Buffer) {
        let notice = self.areas.notice;
        for band in &mut self.panels.list_bands.bands {
            band.cover(buffer);
            if let Some(notice) = notice {
                band.cover_area(notice);
            }
        }
    }
}

/// Leave `rows` blank and skipped, so a front end does not paint them.
fn blank_rows(buffer: &mut Buffer, rows: Rect) {
    aura_ui_widgets::zui_look::cell_lines::host(buffer, rows);
}

/// The list pitch and this frame's bands.
#[derive(Debug, Default)]
pub(crate) struct ListBands {
    pitch: ListPitch,
    bands: Vec<ListBand>,
}

#[cfg(test)]
mod tests;
