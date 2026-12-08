//! Where a canvas of cells is looked at, for any tab that shows one (the
//! GRAPH tab's flow): the pan, the zoom, the
//! screen cells it was drawn in, whether a front end draws it there, the
//! parts of those cells no overlay covers, and a drag of the view.
//!
//! The canvas is a grid of canvas cells; at zoom 1 a canvas cell is a
//! screen cell. A terminal draws at zoom 1, from whole cells; a front end
//! that draws the canvas itself ([`Viewport::set_view`] with `hosted`)
//! zooms between [`MIN_ZOOM`] and [`MAX_ZOOM`] and pans by fractions.
//!
//! # Invariants
//!
//! - The zoom is always within [`MIN_ZOOM`]..=[`MAX_ZOOM`] and finite;
//!   the pan is always finite.
//! - The view the mouse maps through ([`Viewport::view`]) has the pan the
//!   viewport has, once drawn: every move updates both.
//! - `hosted` is never set without a view, and the clip is empty until
//!   the frame that drew the view takes its marks.

use crossterm::event::MouseEventKind;
use ratatui::buffer::{Buffer, Cell, CellDiffOption};
use ratatui::layout::Rect;
use ratatui::style::Color;

/// How far the view zooms out and in.
pub const MIN_ZOOM: f32 = 0.25;
pub const MAX_ZOOM: f32 = 2.0;

/// Canvas columns a notch of the wheel pans sideways, on every canvas.
pub const WHEEL_COLUMNS: f32 = 8.0;

/// How far a notch of the wheel pans a canvas, in canvas cells: `rows`
/// up or down, [`WHEEL_COLUMNS`] sideways with Shift held (`sideways`)
/// or on a wheel that tilts. `None` for an event that is not the wheel.
/// The one rule the GRAPH tab's canvas and SWARM's graph pan by.
#[must_use]
pub fn wheel_pan(kind: MouseEventKind, sideways: bool, rows: f32) -> Option<(f32, f32)> {
    Some(match kind {
        MouseEventKind::ScrollUp if sideways => (-WHEEL_COLUMNS, 0.0),
        MouseEventKind::ScrollDown if sideways => (WHEEL_COLUMNS, 0.0),
        MouseEventKind::ScrollUp => (0.0, -rows),
        MouseEventKind::ScrollDown => (0.0, rows),
        MouseEventKind::ScrollLeft => (-WHEEL_COLUMNS, 0.0),
        MouseEventKind::ScrollRight => (WHEEL_COLUMNS, 0.0),
        _ => return None,
    })
}

/// Where a canvas was drawn in the last frame, for the mouse.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CanvasView {
    /// The screen cells the canvas is in
    pub area: Rect,
    /// Canvas cell at the top left of `area`. The terminal draws from
    /// whole cells; the desktop window from the fraction too.
    pub pan: (f32, f32),
}

impl CanvasView {
    /// The canvas point in the middle of screen cell `(column, row)`,
    /// when the cell is on the canvas.
    #[must_use]
    pub fn canvas_at(&self, column: u16, row: u16) -> Option<(f32, f32)> {
        let area = self.area;
        let inside =
            column >= area.x && column < area.right() && row >= area.y && row < area.bottom();
        inside.then(|| {
            (
                self.pan.0.floor() + f32::from(column - area.x) + 0.5,
                self.pan.1.floor() + f32::from(row - area.y) + 0.5,
            )
        })
    }
}

/// The pan, the zoom and where a canvas was drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct Viewport {
    /// Canvas cell at the top left of the view; anywhere, on the canvas
    /// or off it
    pan: (f32, f32),
    /// How large the front end draws the canvas; always 1 in a terminal
    zoom: f32,
    view: Option<CanvasView>,
    /// Whether the front end draws the canvas in the cells of `view`
    hosted: bool,
    /// The parts of a hosted canvas nothing was drawn over this frame
    clip: Vec<Rect>,
    /// Screen cell a drag that pans the view is at
    drag: Option<(u16, u16)>,
}

impl Default for Viewport {
    fn default() -> Self {
        Self::at((0.0, 0.0), 1.0)
    }
}

impl Viewport {
    /// A view not yet drawn, at `pan` and `zoom`.
    #[must_use]
    pub const fn at(pan: (f32, f32), zoom: f32) -> Self {
        Self {
            pan,
            zoom: zoom.clamp(MIN_ZOOM, MAX_ZOOM),
            view: None,
            hosted: false,
            clip: Vec::new(),
            drag: None,
        }
    }

    /// The same pan and zoom, not drawn anywhere: what is kept of a view
    /// while its canvas is off screen.
    #[must_use]
    pub const fn kept(&self) -> Self {
        Self::at(self.pan, self.zoom)
    }

    /// Canvas cell at the top left of the view.
    #[must_use]
    pub const fn pan(&self) -> (f32, f32) {
        self.pan
    }

    /// How large the canvas is drawn: screen cells to a canvas cell.
    #[must_use]
    pub const fn zoom(&self) -> f32 {
        self.zoom
    }

    /// Where the canvas was drawn in the last frame, if it was.
    #[must_use]
    pub const fn view(&self) -> Option<CanvasView> {
        self.view
    }

    /// Whether the front end draws the canvas.
    #[must_use]
    pub const fn is_hosted(&self) -> bool {
        self.hosted
    }

    /// The parts of [`Self::hosted_area`] no overlay, menu or selection
    /// was drawn over this frame.
    #[must_use]
    pub fn clip(&self) -> &[Rect] {
        &self.clip
    }

    /// Put the view at `pan`, as following a selection does; the view
    /// the mouse maps through moves when it is next drawn.
    pub fn set_pan(&mut self, pan: (f32, f32)) {
        if pan.0.is_finite() && pan.1.is_finite() {
            self.pan = pan;
        }
    }

    /// Remember where the canvas was drawn, and whether the front end
    /// draws it.
    pub fn set_view(&mut self, view: Option<CanvasView>, hosted: bool) {
        self.view = view;
        self.hosted = hosted && view.is_some();
        self.clip.clear();
    }

    /// The screen cells the front end is to draw the canvas in, when it
    /// draws it.
    #[must_use]
    pub fn hosted_area(&self) -> Option<Rect> {
        self.view.filter(|_| self.hosted).map(|view| view.area)
    }

    /// The canvas point in the middle of screen cell `(column, row)`, when
    /// the cell is on the canvas as last drawn.
    #[must_use]
    pub fn canvas_at(&self, column: u16, row: u16) -> Option<(f32, f32)> {
        self.view?.canvas_at(column, row)
    }

    /// Blank the cells of `area` and mark them skipped, for the front end
    /// to draw the canvas in: what [`Self::take_marks`] finds again once
    /// the frame is drawn.
    pub fn mark_hosted(buffer: &mut Buffer, area: Rect) {
        aura_ui_widgets::zui_look::cell_lines::host(buffer, area);
    }

    /// Once the frame is drawn: which cells of a hosted canvas are still
    /// marked skipped, nothing having been drawn over them.
    pub fn take_marks(&mut self, buffer: &mut Buffer) {
        self.clip.clear();
        let Some(area) = self.hosted_area() else {
            return;
        };
        self.clip = take_marks(buffer, area);
    }

    /// Keep a view `width` × `height` canvas cells on a canvas `content`
    /// cells across and down.
    pub fn clamp_pan(&mut self, content: (f32, f32), (width, height): (f32, f32)) {
        let most_x = (content.0 - width).max(0.0);
        let most_y = (content.1 - height).max(0.0);
        self.pan.0 = self.pan.0.clamp(0.0, most_x);
        self.pan.1 = self.pan.1.clamp(0.0, most_y);
    }

    /// Move the view so that canvas point `(x, y)` is in its middle, as
    /// far as a canvas `content` cells across and down goes. Returns
    /// whether it moved, which it does only once drawn.
    pub fn center_on(&mut self, (x, y): (f32, f32), content: (f32, f32)) -> bool {
        let Some(area) = self.view.map(|view| view.area) else {
            return false;
        };
        let width = f32::from(area.width) / self.zoom;
        let height = f32::from(area.height) / self.zoom;
        self.pan = (x - width / 2.0, y - height / 2.0);
        self.clamp_pan(content, (width, height));
        self.move_view();
        true
    }

    /// Move the view `dx` × `dy` canvas cells over the canvas, or off it
    /// any distance. Returns whether it moved.
    pub fn pan_by(&mut self, dx: f32, dy: f32) -> bool {
        let pan = (self.pan.0 + dx, self.pan.1 + dy);
        if !(pan.0.is_finite() && pan.1.is_finite()) {
            return false;
        }
        self.pan = pan;
        self.move_view();
        true
    }

    /// Zoom by `factor`, keeping the canvas point at `anchor` where it is
    /// on screen: `anchor` in screen cells from the view's top left, or
    /// its middle for `None`. Returns whether the zoom changed.
    pub fn zoom_at(&mut self, factor: f32, anchor: Option<(f32, f32)>) -> bool {
        let before = self.zoom;
        let after = (before * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        if !after.is_finite() || after == before {
            return false;
        }
        let (ax, ay) = anchor
            .or_else(|| {
                let area = self.view?.area;
                Some((f32::from(area.width) / 2.0, f32::from(area.height) / 2.0))
            })
            .unwrap_or((0.0, 0.0));
        let pan = (
            self.pan.0 + ax / before - ax / after,
            self.pan.1 + ay / before - ay / after,
        );
        if !(pan.0.is_finite() && pan.1.is_finite()) {
            return false;
        }
        self.pan = pan;
        self.zoom = after;
        self.move_view();
        true
    }

    /// A press at screen cell `(column, row)` on empty canvas starts a
    /// drag of the view.
    pub fn start_drag(&mut self, column: u16, row: u16) {
        self.drag = Some((column, row));
    }

    /// The pointer moved to `(column, row)` with the button down: how far
    /// the view is to pan for it, in canvas cells at zoom 1, while a drag
    /// is under way.
    pub fn drag_to(&mut self, column: u16, row: u16) -> Option<(f32, f32)> {
        let (from_column, from_row) = self.drag?;
        self.drag = Some((column, row));
        Some((
            f32::from(from_column) - f32::from(column),
            f32::from(from_row) - f32::from(row),
        ))
    }

    /// The button came up. Returns whether it ended a drag.
    pub fn end_drag(&mut self) -> bool {
        self.drag.take().is_some()
    }

    /// Move the view the mouse maps through to where the view now is.
    fn move_view(&mut self) {
        if let Some(view) = &mut self.view {
            view.pan = self.pan;
        }
    }
}

/// The cells of `area` in `buffer` still marked skipped once the frame is
/// drawn, nothing having been drawn over them, as rectangles: where a
/// front end that draws a canvas itself draws it. The marks come off, as
/// ratatui sends no skipped cell to the backend and the front end's grid
/// would keep what was there before.
pub(crate) fn take_marks(buffer: &mut Buffer, area: Rect) -> Vec<Rect> {
    // Drawn over without being cleared first, a cell keeps its mark.
    let marked = |cell: &mut Cell| {
        let blank = cell.diff_option == CellDiffOption::Skip
            && cell.symbol() == " "
            && cell.fg == Color::Reset
            && cell.bg == Color::Reset
            && cell.modifier.is_empty();
        cell.set_diff_option(CellDiffOption::None);
        blank
    };
    cell_runs(area, |x, y| marked(&mut buffer[(x, y)]))
}

/// The cells of `area` that `keep` takes, as few rectangles, sorted by
/// row then column: each row's runs, a run under the same run of the row
/// above making it taller. `keep` is asked of every cell, row by row.
pub(crate) fn cell_runs(area: Rect, mut keep: impl FnMut(u16, u16) -> bool) -> Vec<Rect> {
    let mut clip = Vec::new();
    let mut open: Vec<Rect> = Vec::new();
    for y in area.top()..area.bottom() {
        let mut runs: Vec<(u16, u16)> = Vec::new();
        for x in area.left()..area.right() {
            if !keep(x, y) {
                continue;
            }
            match runs.last_mut() {
                Some((start, width)) if *start + *width == x => *width += 1,
                _ => runs.push((x, 1)),
            }
        }
        // A run under the same run of the row above makes it taller.
        let (kept, closed): (Vec<Rect>, Vec<Rect>) = open
            .into_iter()
            .partition(|rect| rect.bottom() == y && runs.contains(&(rect.x, rect.width)));
        clip.extend(closed);
        open = runs
            .into_iter()
            .map(|(x, width)| {
                kept.iter()
                    .find(|rect| rect.x == x && rect.width == width)
                    .map_or(Rect::new(x, y, width, 1), |rect| Rect {
                        height: rect.height + 1,
                        ..*rect
                    })
            })
            .collect();
    }
    clip.extend(open);
    clip.sort_by_key(|rect| (rect.y, rect.x));
    clip
}

#[cfg(test)]
mod tests;
