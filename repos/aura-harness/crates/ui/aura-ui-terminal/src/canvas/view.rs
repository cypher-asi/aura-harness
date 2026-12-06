//! Where the canvas is looked at: the pan, the zoom and the detail the
//! zoom draws at, and turning screen cells into canvas cells and back.
//!
//! The canvas is a grid of cells. A node is [`NODE_W`] by [`NODE_H`] cells
//! of it, wherever it is drawn: zoom scales the canvas onto the screen. The
//! desktop window zooms smoothly between [`MIN_ZOOM`] and [`MAX_ZOOM`]; a
//! terminal can't draw between cells, so it zooms through [`LEVELS`], one
//! [`Detail`] each.
//!
//! # Invariants
//!
//! - The zoom is always within [`MIN_ZOOM`]..=[`MAX_ZOOM`].
//! - After [`View::clamp`], some of the content is always on screen: the
//!   pan can't push it all out of view.

use ratatui::layout::Rect;

/// A node's width, in canvas cells.
pub const NODE_W: u16 = 24;
/// A node's height, in canvas cells.
pub const NODE_H: u16 = 5;

pub const MIN_ZOOM: f32 = 0.25;
pub const MAX_ZOOM: f32 = 2.0;

/// The zooms a terminal draws at, from far out to close in.
pub const LEVELS: [f32; 3] = [0.25, 0.5, 1.0];

/// Canvas cells kept on screen however far the content is panned away.
const KEEP: f32 = 4.0;

/// How much of a node the zoom leaves room for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// One cell per node: its status dot
    Map,
    /// One row per node: icon, name and status
    Compact,
    /// The whole card: name, agent kind, placement and status
    Full,
}

impl Detail {
    /// The detail `zoom` draws at.
    #[must_use]
    pub fn of(zoom: f32) -> Self {
        if zoom >= 0.75 {
            Self::Full
        } else if zoom >= 0.4 {
            Self::Compact
        } else {
            Self::Map
        }
    }
}

/// A rectangle of canvas cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CanvasRect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl CanvasRect {
    #[must_use]
    pub const fn right(&self) -> u16 {
        self.x.saturating_add(self.width)
    }

    #[must_use]
    pub const fn bottom(&self) -> u16 {
        self.y.saturating_add(self.height)
    }

    /// Whether canvas cell `at` is inside it.
    #[must_use]
    pub const fn contains(&self, at: (u16, u16)) -> bool {
        at.0 >= self.x && at.0 < self.right() && at.1 >= self.y && at.1 < self.bottom()
    }

    /// Whether it and `other` share a cell.
    #[must_use]
    pub const fn overlaps(&self, other: &Self) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    /// A node's rectangle, its top-left corner at `at`.
    #[must_use]
    pub const fn node(at: (u16, u16)) -> Self {
        Self {
            x: at.0,
            y: at.1,
            width: NODE_W,
            height: NODE_H,
        }
    }
}

/// The canvas as it is looked at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// Canvas position at the top left of the screen area
    pub pan: (f32, f32),
    /// Screen cells per canvas cell
    pub zoom: f32,
    /// The screen cells the canvas is drawn in
    pub area: Rect,
}

impl Default for View {
    fn default() -> Self {
        Self {
            pan: (0.0, 0.0),
            zoom: 1.0,
            area: Rect::default(),
        }
    }
}

impl View {
    /// The detail the zoom draws nodes at.
    #[must_use]
    pub fn detail(&self) -> Detail {
        Detail::of(self.zoom)
    }

    /// The canvas cell under screen cell `(column, row)`, if it is in the
    /// canvas's area.
    #[must_use]
    pub fn canvas_at(&self, column: u16, row: u16) -> Option<(u16, u16)> {
        let area = self.area;
        let inside =
            column >= area.x && column < area.right() && row >= area.y && row < area.bottom();
        if !inside {
            return None;
        }
        let x = self.pan.0 + f32::from(column - area.x) / self.zoom;
        let y = self.pan.1 + f32::from(row - area.y) / self.zoom;
        Some((to_cell(x), to_cell(y)))
    }

    /// The canvas position under screen position `at`, in screen cells
    /// that may be fractions (a whole cell's middle is `column + 0.5`),
    /// if it is in the canvas's area.
    #[must_use]
    pub fn canvas_point(&self, at: (f32, f32)) -> Option<(f32, f32)> {
        let area = self.area;
        let (left, top) = (f32::from(area.x), f32::from(area.y));
        let inside = at.0 >= left
            && at.0 < f32::from(area.right())
            && at.1 >= top
            && at.1 < f32::from(area.bottom());
        inside.then(|| {
            (
                self.pan.0 + (at.0 - left) / self.zoom,
                self.pan.1 + (at.1 - top) / self.zoom,
            )
        })
    }

    /// Where canvas position `at` is on screen, in cells from the area's
    /// top left; negative or past the area when it is off screen.
    #[must_use]
    pub fn screen_of(&self, at: (f32, f32)) -> (f32, f32) {
        (
            (at.0 - self.pan.0) * self.zoom,
            (at.1 - self.pan.1) * self.zoom,
        )
    }

    /// The canvas cells the area shows.
    #[must_use]
    pub fn visible(&self) -> CanvasRect {
        let width = f32::from(self.area.width) / self.zoom;
        let height = f32::from(self.area.height) / self.zoom;
        CanvasRect {
            x: to_cell(self.pan.0),
            y: to_cell(self.pan.1),
            width: to_cell(width.ceil() + 1.0),
            height: to_cell(height.ceil() + 1.0),
        }
    }

    /// Pan by `(dx, dy)` screen cells.
    pub fn pan_by(&mut self, (dx, dy): (f32, f32)) {
        self.pan.0 += dx / self.zoom;
        self.pan.1 += dy / self.zoom;
    }

    /// Zoom to `zoom`, keeping the canvas cell under screen cell `focus`
    /// (from the area's top left) where it is.
    pub fn zoom_to(&mut self, zoom: f32, focus: (f32, f32)) {
        let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let under = (
            self.pan.0 + focus.0 / self.zoom,
            self.pan.1 + focus.1 / self.zoom,
        );
        self.zoom = zoom;
        self.pan = (under.0 - focus.0 / zoom, under.1 - focus.1 / zoom);
    }

    /// The terminal's next zoom level in (`true`) or out from here.
    #[must_use]
    pub fn next_level(&self, closer: bool) -> f32 {
        let level = if closer {
            LEVELS.iter().find(|&&z| z > self.zoom + f32::EPSILON)
        } else {
            LEVELS.iter().rev().find(|&&z| z < self.zoom - f32::EPSILON)
        };
        level.copied().unwrap_or(self.zoom)
    }

    /// Keep some of `content` on screen and the zoom within its limits.
    pub fn clamp(&mut self, content: CanvasRect) {
        self.zoom = self.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        let width = f32::from(self.area.width) / self.zoom;
        let height = f32::from(self.area.height) / self.zoom;
        let clamp = |pan: f32, start: u16, end: u16, size: f32| {
            let low = f32::from(start) - size + KEEP.min(size);
            let high = f32::from(end) - KEEP.min(size);
            pan.clamp(low.min(high), high.max(low))
        };
        self.pan.0 = clamp(self.pan.0, content.x, content.right(), width);
        self.pan.1 = clamp(self.pan.1, content.y, content.bottom(), height);
    }
}

/// `value` as a canvas cell: never below 0.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_cell(value: f32) -> u16 {
    value.floor().clamp(0.0, f32::from(u16::MAX)) as u16
}
