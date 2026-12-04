//! Where a band's lines are painted.
//!
//! The drawn rows share the band's pixel span, so the strip a taller
//! pitch would leave under the last whole item is split across the
//! lines. A band that starts under a panel's top border and ends on its
//! bottom border runs from stroke to stroke: the stroke sits in the
//! middle of its cell, half a cell outside the interior.

use crate::grid::Metrics;
use aura_ui_terminal::ListBand;
use ratatui::buffer::Cell;

/// Where a band's lines go, the one place every part of a list row is
/// placed by. Text, glyphs, spinners, badges and highlights are drawn by
/// one brush whose cell is as tall as the row, so each is centred in its
/// line the same way, and the pointer is mapped back through the same
/// lines.
///
/// An item's line is [`ListBand::tall`]; a heading's title and the
/// pinned row under the band are a single-line row,
/// [`ListBand::single`], whatever the items' lines are. All of them are
/// scaled by one factor so the drawn rows, and the pinned row, fill the
/// band's span exactly, but for a band led by a heading
/// ([`ListBand::lead`]): that first row keeps the lead's height, so the
/// first heading of every panel is painted alike, and the rest share
/// what is left.
#[derive(Debug, Clone, Copy)]
pub(super) struct RowPitch<'b> {
    /// A grid row's height
    pub grid: f32,
    /// An item's drawn line's height
    pub line: f32,
    /// How many of the band's rows are drawn
    pub shown: u16,
    /// How far above the band's first grid row the block starts
    pub rise: f32,
    /// How far below the band's last grid row, or its pinned row, the
    /// block ends
    pub drop: f32,
    /// A heading's or the pinned row's height
    single: f32,
    /// The first drawn row's height, unscaled, when it is a heading that
    /// leads the band ([`ListBand::lead`])
    lead: Option<f32>,
    /// The drawn rows that are headings, in order
    heads: &'b [u16],
    /// The band's next grid row is its pinned row
    pinned: bool,
}

impl<'b> RowPitch<'b> {
    /// The pitch `band` is painted at. `cells` is the grid, `cols` wide,
    /// so a horizontal border against the band pulls the block out to
    /// that stroke.
    pub(super) fn of(metrics: Metrics, band: &'b ListBand, cells: &[Cell], cols: usize) -> Self {
        let grid = metrics.cell.height;
        let pinned = band.pinned;
        let rows = band.rows.end.saturating_sub(band.rows.start) + u16::from(pinned);
        let (rise, drop) = inset(band, cells, cols, grid);
        let span = f32::from(rows) * grid + rise + drop;
        let shown = band.shown;
        let heads = band.heads.as_slice();
        let mut pitch = Self {
            grid,
            line: f32::from(band.tall),
            shown,
            rise,
            drop,
            single: f32::from(band.single),
            lead: None,
            heads,
            pinned,
        };
        let nominal = pitch.nominal(shown) + if pinned { pitch.single } else { 0.0 };
        if let Some(lead) = pitch.fitting_lead(band, (span, nominal)) {
            // The lead keeps its height; the rows under it share the rest.
            let scale = (span - lead) / (nominal - pitch.single);
            pitch.line *= scale;
            pitch.single *= scale;
            pitch.lead = Some(lead);
        } else if shown > 0 && nominal > 0.0 && (span - nominal).abs() >= 0.5 {
            let scale = span / nominal;
            pitch.line *= scale;
            pitch.single *= scale;
        }
        pitch
    }

    /// `band`'s lead, when its first drawn row is a heading and rows
    /// under it share what the band's `span` leaves them: the rows'
    /// `nominal` heights, the lead's row included as a heading's, less
    /// that row, and the span less the lead, both more than nothing.
    fn fitting_lead(self, band: &ListBand, (span, nominal): (f32, f32)) -> Option<f32> {
        let lead = f32::from(band.lead?);
        let rest = nominal - self.single;
        let leads = self.heads.first() == Some(&0) && self.shown > 0;
        (leads && rest > 0.0 && span - lead > 0.0).then_some(lead)
    }

    /// The heights of the drawn rows before row `k`, added up: the lead,
    /// when there is one, in place of the first row's.
    fn nominal(self, k: u16) -> f32 {
        let heads = self.heads.partition_point(|&head| head < k);
        let heads = u16::try_from(heads).unwrap_or(k).min(k);
        let rows = f32::from(k - heads) * self.line + f32::from(heads) * self.single;
        match self.lead {
            Some(lead) if k > 0 => rows - self.single + lead,
            _ => rows,
        }
    }

    /// The top of the band's row `k`, below the band's first grid row.
    /// The first drawn row starts `rise` above that row.
    pub(super) fn top(self, k: u16) -> f32 {
        if k <= self.shown {
            -self.rise + self.nominal(k)
        } else {
            -self.rise + self.nominal(self.shown) + f32::from(k - self.shown) * self.grid
        }
    }

    /// Whether the band has a pinned row under it.
    pub(super) const fn has_pinned(self) -> bool {
        self.pinned
    }

    /// The top of the pinned row, below the band's first grid row: right
    /// under the drawn rows.
    pub(super) fn pinned_top(self) -> f32 {
        self.top(self.shown)
    }

    /// The bottom of the pinned row, below the band's first grid row.
    pub(super) fn pinned_bottom(self) -> f32 {
        self.pinned_top() + self.single
    }

    /// The band's row at `into` pixels below the painted block's top.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub(super) fn row_at(self, into: f32) -> u16 {
        if self.line <= 0.0 {
            return 0;
        }
        let at = into - self.rise;
        let stretched = self.top(self.shown);
        if at < stretched {
            // The last drawn row whose top is at or above the point.
            let (mut low, mut high) = (0, self.shown);
            while high - low > 1 {
                let mid = low + (high - low) / 2;
                if self.top(mid) <= at {
                    low = mid;
                } else {
                    high = mid;
                }
            }
            low
        } else if self.grid <= 0.0 {
            self.shown
        } else {
            self.shown + ((at - stretched) / self.grid).floor() as u16
        }
    }

    /// The whole pixels from `top` to `bottom`, both rounded as the rows
    /// are placed. A line of part of a pixel painted at its own height
    /// would leave the screen showing between two rows.
    fn whole(top: f32, bottom: f32) -> f32 {
        bottom.round() - top.round()
    }

    /// The whole pixels the drawn row `k` is tall, from its top to the
    /// next row's.
    fn height(self, k: u16) -> f32 {
        Self::whole(self.top(k), self.top(k + 1))
    }

    /// A brush's metrics for a row `height` pixels tall: a cell as tall
    /// as the row, so its text, glyphs and background fill it, centred.
    fn sized(metrics: Metrics, height: f32) -> Metrics {
        Metrics {
            cell: crate::geom::Size::new(metrics.cell.width, height),
            ..metrics
        }
    }

    /// The metrics of the brush that paints the drawn row `k`.
    pub(super) fn metrics(self, metrics: Metrics, k: u16) -> Metrics {
        Self::sized(metrics, self.height(k))
    }

    /// The metrics of the brush that paints the pinned row.
    pub(super) fn pinned_metrics(self, metrics: Metrics) -> Metrics {
        Self::sized(metrics, self.pinned_height())
    }

    /// The whole pixels the pinned row is tall.
    fn pinned_height(self) -> f32 {
        Self::whole(self.pinned_top(), self.pinned_bottom())
    }

    /// Cache key for quads built for the drawn row `k`, by its height.
    pub(super) fn key(self, k: u16) -> u32 {
        key_of(self.height(k))
    }

    /// Cache key for quads built for the pinned row, by its height.
    pub(super) fn pinned_key(self) -> u32 {
        key_of(self.pinned_height())
    }
}

/// Cache key for quads built for a row `height` pixels tall.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn key_of(height: f32) -> u32 {
    (height * 64.0).round() as u32
}

/// How far `band` reaches past its grid rows to meet a horizontal border
/// on either end, in pixels. No border, no reach.
fn inset(band: &ListBand, cells: &[Cell], cols: usize, grid: f32) -> (f32, f32) {
    let half = grid / 2.0;
    let x = band.columns.start;
    let rise = (band.rows.start > 0 && hbar(cells, cols, band.rows.start - 1, x)).then_some(half);
    let foot = band.rows.end.saturating_add(u16::from(band.pinned));
    let drop = hbar(cells, cols, foot, x).then_some(half);
    (rise.unwrap_or(0.0), drop.unwrap_or(0.0))
}

/// Whether the cell at (`x`, `y`) of the grid `cells`, `cols` wide, is a
/// horizontal panel border.
pub(super) fn hbar(cells: &[Cell], cols: usize, y: u16, x: u16) -> bool {
    if cols == 0 {
        return false;
    }
    let index = usize::from(y) * cols + usize::from(x);
    let Some(cell) = cells.get(index) else {
        return false;
    };
    let mut chars = cell.symbol().chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => is_horizontal_box(c),
        _ => false,
    }
}

/// The box-drawing characters with a horizontal stroke, light or heavy.
/// The panel borders are these.
const HORIZONTAL_BOX: &str = "─┄┈╌━┅┉╍┌┍┎┏┐┑┒┓└┕┖┗┘┙┚┛├┝┠┣┤┥┨┫┬┯┰┳┴┷┸┻┼┿╂╋╴╶╸╺╼╾";

/// A box-drawing character with a horizontal stroke. The panel borders
/// are these, light or heavy.
fn is_horizontal_box(c: char) -> bool {
    HORIZONTAL_BOX.contains(c)
}
