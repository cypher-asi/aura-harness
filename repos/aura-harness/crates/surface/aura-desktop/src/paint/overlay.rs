//! The popups over the frame, painted as a layer of their own: the
//! right-click menu, the hover cards, the context card and the slash and
//! mention menus.
//!
//! The terminal UI records the frame as it is with no popup and keeps
//! what the popups hid ([`Overlay`]). The window paints the grid with
//! those cells put back ([`without_overlay`]), so the chat, lists and
//! text under a popup are laid out exactly as with none open, and then
//! paints the popups' boxes from the grid as drawn on top of everything
//! ([`OverlayLayer`]): each box an opaque fill, then its rows a cell tall
//! as a terminal shows them, its own words in the content face. Opening,
//! hovering or closing a popup moves nothing under it.

use super::brush::{content_columns, marks_on, Brush, Row};
use super::menu_card::{menu_frames, paint_menu};
use super::{Painter, View};
use crate::geom::Size;
use crate::scene::Layers;
use crate::tab_bar;
use crate::text::{self, TextSystem};
use crate::zui_paint::solid;
use aura_ui_terminal::{CellRun, NoticeLift, Overlay};
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::{Position, Rect};
use std::borrow::Cow;
use std::ops::Range;

/// `buffer`, drawn with the popups of `overlay` over it, as it is with
/// none.
#[must_use]
pub fn without_overlay<'b>(buffer: &'b Buffer, overlay: &Overlay) -> Cow<'b, Buffer> {
    if overlay.is_empty() {
        return Cow::Borrowed(buffer);
    }
    let mut base = buffer.clone();
    overlay.restore(&mut base.content, base.area.width);
    Cow::Owned(base)
}

/// The popups' boxes over the grid, and the grid as drawn with them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OverlayLayer {
    /// The boxes, in the order they were drawn
    areas: Vec<Rect>,
    /// The grid as drawn, popups included, row after row; empty when no
    /// popup is open
    cells: Vec<Cell>,
    /// The popups' own words in the content face
    content: Vec<CellRun>,
    cols: u16,
    /// The boxes that are right-click menus, painted as cards by the
    /// pixel ([`super::menu_card`])
    menus: Vec<Rect>,
}

impl OverlayLayer {
    /// The popups of `overlay` in `drawn`, the grid `cols` wide as drawn.
    #[must_use]
    pub fn new(overlay: &Overlay, drawn: &[Cell], cols: u16) -> Self {
        if overlay.is_empty() {
            return Self::default();
        }
        Self {
            areas: overlay.areas().collect(),
            cells: drawn.to_vec(),
            content: overlay.content_runs().to_vec(),
            cols,
            menus: Vec::new(),
        }
    }

    /// The layer, with `menus`, those of its boxes that are right-click
    /// menus, painted as cards.
    #[must_use]
    pub fn with_menus(mut self, menus: Vec<Rect>) -> Self {
        self.menus = menus
            .into_iter()
            .filter(|menu| self.areas.contains(menu))
            .collect();
        self
    }

    /// The boxes that are right-click menus.
    pub(super) fn menus(&self) -> &[Rect] {
        &self.menus
    }

    /// The parts of grid row `y` inside `columns` set in the content face.
    pub(super) fn content_in(&self, y: usize, columns: &Range<usize>) -> Vec<Range<usize>> {
        inside(content_columns(&self.content, y), columns)
    }

    /// Whether no popup is open.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.areas.is_empty()
    }

    /// Whether a popup is over grid cell `cell`.
    #[must_use]
    pub fn covers(&self, cell: Position) -> bool {
        self.areas.iter().any(|area| area.contains(cell))
    }

    /// Grid row `y` as drawn, popups included.
    pub(super) fn row(&self, y: u16) -> Option<&[Cell]> {
        let cols = usize::from(self.cols);
        let start = usize::from(y) * cols;
        self.cells.get(start..start + cols)
    }

    /// Screen row `y`, `row`, with the popups' cells over it, as the
    /// window shows it.
    #[must_use]
    pub fn over<'a>(&self, y: u16, mut row: Cow<'a, [Cell]>) -> Cow<'a, [Cell]> {
        let Some(drawn) = self.row(y) else {
            return row;
        };
        let crossing = self
            .areas
            .iter()
            .filter(|area| area.y <= y && y < area.bottom());
        for area in crossing {
            let columns = usize::from(area.x)..usize::from(area.right());
            let cells = drawn.get(columns.clone());
            if let (Some(slots), Some(cells)) = (row.to_mut().get_mut(columns), cells) {
                slots.clone_from_slice(cells);
            }
        }
        row
    }
}

impl Painter {
    /// Show `layer` over the frames painted from now on.
    pub fn set_overlay(&mut self, layer: OverlayLayer) {
        self.overlay = layer;
    }

    /// The popups over the frame.
    #[must_use]
    pub const fn overlay(&self) -> &OverlayLayer {
        &self.overlay
    }

    /// Paint over the scene last painted from `view`: the border `lift`
    /// says is between two rows, then the popups on top of everything.
    pub fn paint_over(&mut self, view: &View<'_>, lift: Option<&NoticeLift>) {
        if let Some(lift) = lift {
            self.lift_notice(view, lift);
        }
        if !self.overlay.is_empty() {
            text::with(|text| self.paint_overlay_with(view, text));
        }
    }

    /// The popups over the scene last painted from `view`, with the fonts
    /// and atlas of `text`.
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    pub fn paint_overlay_with(&mut self, view: &View<'_>, text: &mut TextSystem) {
        let metrics = view.metrics;
        let bar = tab_bar::height(&metrics);
        let area = Size::new(view.size.width, (view.size.height - bar).max(0.0));
        let origin = metrics.origin(area, view.cols);
        let mut brush = Brush {
            text,
            metrics,
            palette: view.palette,
            origin: origin.x,
            corner: 0,
        };
        // On the grid's rows, as `Painter::lay_out` puts them.
        let top = (bar + origin.y) as i32;
        let layer = std::mem::take(&mut self.overlay);
        let menus = menu_frames(layer.menus(), origin, metrics.cell, area.height);
        // Box by box, so one drawn over another hides it.
        for area in &layer.areas {
            self.scratch.clear();
            if let Some(menu) = menus.iter().find(|menu| menu.area() == *area) {
                paint_menu(&mut brush, &layer, menu, bar, &mut self.scratch);
            } else {
                self.paint_box(&mut brush, &layer, *area, top);
            }
            self.scene.quads.extend_from_slice(&self.scratch.under);
            self.scene.quads.extend_from_slice(&self.scratch.over);
        }
        self.overlay = layer;
    }

    /// Paint the popup box `area` of `layer` into the scratch layers, its
    /// rows on the grid's, the first `top` pixels down the window.
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    fn paint_box(&mut self, brush: &mut Brush<'_>, layer: &OverlayLayer, area: Rect, top: i32) {
        let height = brush.metrics.cell.height as i32;
        let columns = usize::from(area.x)..usize::from(area.right());
        let (x0, x1) = (
            brush.x_at(columns.start).round(),
            brush.x_at(columns.end).round(),
        );
        let y0 = top + i32::from(area.y) * height;
        let rows = i32::from(area.height) * height;
        let under = &mut self.scratch.under;
        solid(
            under,
            (x0, y0 as f32, x1 - x0, rows as f32),
            brush.palette.bg,
            0.0,
        );
        for y in area.y..area.bottom() {
            let Some(cells) = layer.row(y) else {
                continue;
            };
            let content = inside(content_columns(&layer.content, usize::from(y)), &columns);
            let marks = marks_on(&layer.content, usize::from(y));
            let looks = brush.marked_looks(cells, &marks);
            let row = Row {
                cells,
                looks: &looks,
            };
            let mut piece = Layers::default();
            brush.piece(&mut piece, &row, columns.clone(), None, &content);
            self.scratch
                .extend_lowered(&piece, top + i32::from(y) * height);
        }
    }
}

/// The parts of `runs` inside `columns`.
fn inside(runs: Vec<Range<usize>>, columns: &Range<usize>) -> Vec<Range<usize>> {
    runs.into_iter()
        .map(|run| run.start.max(columns.start)..run.end.min(columns.end))
        .filter(|run| !run.is_empty())
        .collect()
}
