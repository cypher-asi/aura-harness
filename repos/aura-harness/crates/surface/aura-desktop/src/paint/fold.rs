// Cell coordinates become pixel positions.
#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]

//! A list opening or closing under its fold chevron.
//!
//! The terminal UI draws the list at its new length in the same frame the
//! chevron flips, so the rows would jump. While the chevron turns, the
//! quads of the rows it reveals are cut to the gap it has opened so far,
//! and the quads of the rows below them slide with that edge. A row
//! closing is kept from the frame before the click and drawn back into
//! the gap it is leaving.

use super::View;
use crate::scene::Quad;
use crate::tab_bar;
use aura_ui_terminal::ListBand;
use std::ops::Range;

/// A list part way between closed and open, in step with its chevron.
#[derive(Clone)]
pub struct Fold<'a> {
    /// Content columns of the list, in grid cells
    pub columns: Range<usize>,
    /// First grid row under the chevron
    pub start: u16,
    /// First grid row that stays where the list drew it
    pub end: u16,
    /// How many rows the open list has that the closed one does not
    pub shift: u16,
    /// The chevron is turning toward open
    pub opening: bool,
    /// 0 when the list is closed, 1 when it is open
    pub open: f32,
    /// The revealed rows as they were painted open, for a list closing
    pub children: &'a [Quad],
}

/// Move `quads` so `fold` is drawn `fold.open` of the way open. `view` is
/// the frame they were just painted for, which is the list's settled
/// state: open while [`Fold::opening`], closed otherwise.
pub(super) fn apply(quads: &mut Vec<Quad>, view: &View<'_>, fold: &Fold<'_>) {
    let Some(place) = Place::new(view, fold) else {
        return;
    };
    let mut kept = Vec::with_capacity(quads.len() + fold.children.len());
    for quad in quads.drain(..) {
        if let Some(quad) = place.adjust(quad) {
            kept.push(quad);
        }
    }
    if !fold.opening && place.shown > 0 {
        for quad in fold.children {
            if let Some(quad) = quad.clipped(place.reveal.start, place.reveal.end) {
                kept.push(quad);
            }
        }
    }
    *quads = kept;
}

/// The quads of `quads` that are the revealed rows of a list `view` just
/// painted open: from grid row `start`, `shift` of them, inside `columns`.
pub(crate) fn children_of(
    quads: &[Quad],
    view: &View<'_>,
    columns: Range<usize>,
    start: u16,
    shift: u16,
) -> Vec<Quad> {
    let fold = Fold {
        columns,
        start,
        end: start.saturating_add(shift),
        shift,
        opening: true,
        open: 1.0,
        children: &[],
    };
    let Some(place) = Place::new(view, &fold) else {
        return Vec::new();
    };
    quads
        .iter()
        .copied()
        .filter(|quad| {
            place
                .row_of(*quad)
                .is_some_and(|row| row < start.saturating_add(shift))
        })
        .collect()
}

/// Where the fold sits in the window, and how far it is open.
struct Place<'a> {
    metrics: crate::grid::Metrics,
    bands: &'a [ListBand],
    opening: bool,
    open: f32,
    start: u16,
    end: u16,
    shift: u16,
    origin_y: i32,
    left: i32,
    right: i32,
    max_h: u32,
    /// The top of the first row that moves
    top: i32,
    /// How much of the revealed rows is open, in pixels
    shown: i32,
    reveal: Range<i32>,
    viewport: Range<i32>,
}

impl<'a> Place<'a> {
    fn new(view: &'a View<'_>, fold: &Fold<'_>) -> Option<Self> {
        if fold.shift == 0 || fold.columns.is_empty() || fold.start >= fold.end {
            return None;
        }
        let metrics = view.metrics;
        let (origin_x, origin_y) = grid_origin(view);
        let top = row_top(metrics, view.bands, origin_y, fold.start);
        let gap = row_top(
            metrics,
            view.bands,
            origin_y,
            fold.start.saturating_add(fold.shift),
        ) - top;
        if gap <= 0 {
            return None;
        }
        let open = fold.open.clamp(0.0, 1.0);
        let shown = (open * gap as f32).round() as i32;
        let bottom = row_top(metrics, view.bands, origin_y, fold.end).max(top);
        let width = metrics.cell.width;
        Some(Self {
            metrics,
            bands: view.bands,
            opening: fold.opening,
            open,
            start: fold.start,
            end: fold.end,
            shift: fold.shift,
            origin_y,
            left: (origin_x + (fold.columns.start as f32 - 0.4) * width).round() as i32,
            right: (origin_x + (fold.columns.end as f32 + 0.4) * width).round() as i32,
            max_h: max_row(metrics, view.bands),
            top,
            shown,
            reveal: top..top + shown,
            viewport: top..bottom,
        })
    }

    /// The grid row `quad` was painted on, when it is one of the rows the
    /// fold moves.
    fn row_of(&self, quad: Quad) -> Option<u16> {
        if quad.h == 0 || quad.h > self.max_h || quad.w == 0 {
            return None;
        }
        let cx = quad.x + i32::try_from(quad.w / 2).unwrap_or(i32::MAX);
        if cx < self.left || cx >= self.right {
            return None;
        }
        let cy = quad.y + i32::try_from(quad.h / 2).unwrap_or(0);
        if cy < self.top || cy >= self.viewport.end {
            return None;
        }
        let row = row_at(self.metrics, self.bands, self.origin_y, cy);
        (row >= self.start && row < self.end).then_some(row)
    }

    /// `quad` slid and cut for the fold, or as it was when the fold does
    /// not move it. `None` when the fold cuts it away entirely.
    fn adjust(&self, quad: Quad) -> Option<Quad> {
        let Some(row) = self.row_of(quad) else {
            return Some(quad);
        };
        let revealed = self.opening && row < self.start.saturating_add(self.shift);
        let dy = if revealed { 0 } else { self.slide(row) };
        let moved = if dy == 0 { quad } else { quad.lowered(dy) };
        let clip = if revealed {
            self.reveal.clone()
        } else {
            self.viewport.clone()
        };
        moved.clipped(clip.start, clip.end)
    }

    /// Pixels `row` is drawn below where the settled frame painted it.
    fn slide(&self, row: u16) -> i32 {
        let here = row_top(self.metrics, self.bands, self.origin_y, row);
        let delta = if self.opening {
            let from = row.saturating_sub(self.shift);
            here - row_top(self.metrics, self.bands, self.origin_y, from)
        } else {
            let to = row.saturating_add(self.shift);
            row_top(self.metrics, self.bands, self.origin_y, to) - here
        };
        let along = (self.open * delta as f32).round() as i32;
        if self.opening {
            along - delta
        } else {
            along
        }
    }
}

/// The window's x of the grid's left edge, and the y of its first row.
fn grid_origin(view: &View<'_>) -> (f32, i32) {
    let metrics = view.metrics;
    let bar = tab_bar::height(&metrics);
    let area = crate::geom::Size::new(view.size.width, (view.size.height - bar).max(0.0));
    let origin = metrics.origin(area, view.cols);
    (origin.x, (bar + origin.y) as i32)
}

/// Where grid row `y` is painted, the top of its quads.
fn row_top(metrics: crate::grid::Metrics, bands: &[ListBand], origin_y: i32, y: u16) -> i32 {
    let cell = metrics.cell.height as i32;
    let row_top = origin_y + i32::from(y) * cell;
    let Some(band) = band_at(bands, metrics.cell.height, y) else {
        return row_top;
    };
    let k = y - band.rows.start;
    let rel = if k < band.shown {
        f32::from(k) * f32::from(band.tall)
    } else {
        f32::from(band.shown) * f32::from(band.tall)
            + f32::from(k - band.shown) * metrics.cell.height
    };
    let band_top = row_top - (f32::from(k) * metrics.cell.height).round() as i32;
    band_top + rel.round() as i32
}

/// The grid row whose painted span holds `px`, a window y.
fn row_at(metrics: crate::grid::Metrics, bands: &[ListBand], origin_y: i32, px: i32) -> u16 {
    let cell = (metrics.cell.height as i32).max(1);
    let guess = ((px - origin_y) / cell).clamp(0, i32::from(u16::MAX));
    let mut y = u16::try_from(guess).unwrap_or(0);
    while y > 0 && row_top(metrics, bands, origin_y, y) > px {
        y -= 1;
    }
    while y < u16::MAX {
        let next = row_top(metrics, bands, origin_y, y + 1);
        if next > row_top(metrics, bands, origin_y, y) && next <= px {
            y += 1;
        } else {
            break;
        }
    }
    y
}

/// The tallest a list row is painted, plus a little, so a row's quads
/// move and a scrollbar or a border, which run the length of the panel,
/// stays.
fn max_row(metrics: crate::grid::Metrics, bands: &[ListBand]) -> u32 {
    let cell = (metrics.cell.height.round() as u32).max(1);
    let tall = bands
        .iter()
        .map(|band| u32::from(band.tall))
        .max()
        .unwrap_or(0);
    tall.max(cell).saturating_add(8)
}

/// The stretched band `y` is in, when its rows are taller than the grid's.
fn band_at(bands: &[ListBand], cell: f32, y: u16) -> Option<&ListBand> {
    bands
        .iter()
        .find(|band| band.rows.contains(&y) && (f32::from(band.tall) - cell).abs() >= 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chrome::Chrome;
    use crate::grid::{Metrics, Palette};
    use crate::paint::{Painter, View};
    use crate::scene::Fill;
    use crate::tab_bar::Bar;
    use crate::text::TextSystem;
    use ratatui::buffer::Buffer;
    use ratatui::layout::Rect;
    use ratatui::style::{Color as TermColor, Style};

    const COLS: u16 = 20;
    const ROWS: u16 = 4;
    const BLUE: (u8, u8, u8) = (0, 0, 200);
    const RED: (u8, u8, u8) = (200, 0, 0);

    fn metrics() -> Metrics {
        Metrics::new(14.0)
    }

    fn paint(buffer: &Buffer, fold: Option<Fold<'_>>) -> Vec<Quad> {
        let palette = Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber"));
        let (bar, chrome) = (Bar::default(), Chrome::default());
        let metrics = metrics();
        let view = View {
            size: crate::geom::Size::new(168.0, 29.0 + 9.0 + 72.0 + 9.0),
            cells: &buffer.content,
            cols: COLS,
            rows: ROWS,
            prose: &[],
            content: &[],
            panes: &[],
            bands: &[],
            lists: &[],
            cursor: None,
            metrics,
            palette,
            bar: &bar,
            chrome: &chrome,
            slide: None,
            slides: &[],
            canvas: None,
            workflow: None,
            context: None,
            fold,
        };
        let mut text = TextSystem::new();
        Painter::default()
            .paint_with(&view, &mut text)
            .quads
            .clone()
    }

    fn fills(quads: &[Quad], (r, g, b): (u8, u8, u8)) -> Vec<(i32, u32)> {
        quads
            .iter()
            .filter(|quad| quad.fill == Fill::Solid && quad.color[..3] == [r, g, b])
            .map(|quad| (quad.y, quad.h))
            .collect()
    }

    fn row(text: &str, y: u16, color: TermColor) -> Buffer {
        let mut buffer = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
        buffer.set_string(0, y, text, Style::default().bg(color));
        buffer
    }

    /// The open list: a child on row 1, the next row under it.
    fn open_list() -> Buffer {
        let mut buffer = row("child", 1, TermColor::Rgb(BLUE.0, BLUE.1, BLUE.2));
        buffer.set_string(
            0,
            2,
            "next",
            Style::default().bg(TermColor::Rgb(RED.0, RED.1, RED.2)),
        );
        buffer
    }

    fn fold_of(opening: bool, open: f32, children: &[Quad]) -> Fold<'_> {
        Fold {
            columns: 0..usize::from(COLS),
            start: 1,
            end: 4,
            shift: 1,
            opening,
            open,
            children,
        }
    }

    #[test]
    fn a_list_opening_grows_its_new_row_and_slides_the_rows_under_it_down() {
        let open = open_list();
        let settled = paint(&open, None);
        let (child, next) = (fills(&settled, BLUE)[0], fills(&settled, RED)[0]);
        assert_eq!(next.0 - child.0, 18, "a grid row apart");

        let closed = paint(&open, Some(fold_of(true, 0.0, &[])));
        assert!(fills(&closed, BLUE).is_empty(), "the new row is still shut");
        assert_eq!(
            fills(&closed, RED),
            [(child.0, 18)],
            "the next row is up where it was"
        );

        let half = paint(&open, Some(fold_of(true, 0.5, &[])));
        assert_eq!(fills(&half, BLUE), [(child.0, 9)], "half the new row");
        assert_eq!(
            fills(&half, RED),
            [(child.0 + 9, 18)],
            "the next row has come down that far"
        );
        assert_eq!(
            fills(&paint(&open, Some(fold_of(true, 1.0, &[]))), BLUE),
            [child]
        );
        assert_eq!(
            fills(&paint(&open, Some(fold_of(true, 1.0, &[]))), RED),
            [next]
        );
    }

    #[test]
    fn a_list_closing_shrinks_the_row_it_hides_and_slides_the_rows_under_it_up() {
        let open = open_list();
        let (settled, children) = open_children(&open);
        assert!(!children.is_empty(), "the open row was painted");
        let (child, next) = (fills(&settled, BLUE)[0], fills(&settled, RED)[0]);

        let mut closed = Buffer::empty(Rect::new(0, 0, COLS, ROWS));
        closed.set_string(
            0,
            1,
            "next",
            Style::default().bg(TermColor::Rgb(RED.0, RED.1, RED.2)),
        );
        let still = paint(&closed, Some(fold_of(false, 1.0, &children)));
        assert_eq!(
            fills(&still, BLUE),
            [child],
            "the row still fills its place"
        );
        assert_eq!(
            fills(&still, RED),
            [next],
            "and the next row is still below it"
        );

        let half = paint(&closed, Some(fold_of(false, 0.5, &children)));
        assert_eq!(fills(&half, BLUE), [(child.0, 9)]);
        assert_eq!(fills(&half, RED), [(child.0 + 9, 18)]);
        let shut = paint(&closed, Some(fold_of(false, 0.0, &children)));
        assert!(fills(&shut, BLUE).is_empty());
        assert_eq!(fills(&shut, RED), [(child.0, 18)]);
    }

    /// The open list painted, and the quads of the row it is about to hide.
    fn open_children(buffer: &Buffer) -> (Vec<Quad>, Vec<Quad>) {
        let palette = Palette::from_theme(&aura_ui_terminal::Theme::by_name("cyber"));
        let (bar, chrome) = (Bar::default(), Chrome::default());
        let metrics = metrics();
        let view = View {
            size: crate::geom::Size::new(168.0, 29.0 + 9.0 + 72.0 + 9.0),
            cells: &buffer.content,
            cols: COLS,
            rows: ROWS,
            prose: &[],
            content: &[],
            panes: &[],
            bands: &[],
            lists: &[],
            cursor: None,
            metrics,
            palette,
            bar: &bar,
            chrome: &chrome,
            slide: None,
            slides: &[],
            canvas: None,
            workflow: None,
            context: None,
            fold: None,
        };
        let mut text = TextSystem::new();
        let quads = Painter::default()
            .paint_with(&view, &mut text)
            .quads
            .clone();
        let children = children_of(&quads, &view, 0..usize::from(COLS), 1, 1);
        (quads, children)
    }
}
