//! The size ladder: how a tile of a whole number of pixels is drawn
//! (`docs/generative-avatars.md`, **Size ladder**).
//!
//! Rounding is half away from zero on exact integers, as the reference
//! script's `f64` arithmetic gives: `f32` would round `25 × 0.22` (and
//! `75 × 0.22`) down, a pixel short of the script's radius.

use super::{Avatar, Tier};

/// The 1 px border round a full or pooled tile.
const BORDER_PX: u32 = 1;

/// What a tile of a given side draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    /// 28 px and up: the 8 by 8 grid in a bordered tile
    Full,
    /// 16 to 27 px: the pooled 4 by 4 grid in a bordered tile
    Pooled,
    /// 8 to 15 px: the pooled grid, its corners Ground, no border or gaps
    Bare,
    /// Under 8 px: one solid tile, telling agents from the human only
    Solid,
}

/// How a tile `side` pixels square is laid out, every length in whole
/// pixels from the tile's top-left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Layout {
    pub side: u32,
    pub kind: Kind,
    /// Cells a side: 8, 4, or 0 for a solid tile
    pub cells: u32,
    /// From one cell's left to the next's
    pub pitch: u32,
    /// A lit square's side: the pitch less the gap
    pub bit: u32,
    /// The grid's top-left inside the tile, on both axes
    pub offset: u32,
    /// The border's width: 1 px, or 0
    pub border: u32,
    /// The tile's corner radius
    pub radius: u32,
    /// The ground's corner radius inside the border; the tile's without
    pub inner_radius: u32,
}

/// One cell drawn above the ground: its square's top-left and side in
/// the tile, and its tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Bit {
    pub x: u32,
    pub y: u32,
    pub side: u32,
    pub tier: Tier,
}

/// `numerator / denominator` rounded half away from zero.
const fn rounded(numerator: u32, denominator: u32) -> u32 {
    numerator.saturating_add(denominator / 2) / denominator
}

/// The app's corner radius for a square `side` pixels: `side × 0.22`.
const fn radius_of(side: u32) -> u32 {
    rounded(side.saturating_mul(22), 100)
}

impl Layout {
    /// The layout of a tile `side` pixels square.
    #[must_use]
    pub const fn of(side: u32) -> Self {
        let radius = radius_of(side);
        let (kind, cells, pitch, border) = if side >= 28 {
            let pad = max(2, rounded(side, 18));
            (Kind::Full, 8, (side - 2 * pad) / 8, BORDER_PX)
        } else if side >= 16 {
            (Kind::Pooled, 4, (side - 4) / 4, BORDER_PX)
        } else if side >= 8 {
            (Kind::Bare, 4, side / 4, 0)
        } else {
            (Kind::Solid, 0, 0, 0)
        };
        let gap = match kind {
            Kind::Full | Kind::Pooled => max(1, rounded(pitch, 4)),
            Kind::Bare | Kind::Solid => 0,
        };
        let inner_radius = if border > 0 {
            radius_of(side - 2 * border)
        } else {
            radius
        };
        let offset = match kind {
            Kind::Solid => 0,
            Kind::Full | Kind::Pooled | Kind::Bare => (side - cells * pitch) / 2,
        };
        Self {
            side,
            kind,
            cells,
            pitch,
            bit: pitch - gap,
            offset,
            border,
            radius,
            inner_radius,
        }
    }
}

const fn max(a: u32, b: u32) -> u32 {
    if a > b {
        a
    } else {
        b
    }
}

impl Avatar {
    /// The squares drawn above the ground at `layout`, one a cell that is
    /// not Ground: the full grid, the pooled one (its corners masked when
    /// bare), or none for a solid tile.
    #[must_use]
    pub fn bits(&self, layout: &Layout) -> Vec<Bit> {
        let tiers: Vec<Vec<Tier>> = match layout.kind {
            Kind::Full => self.grid().iter().map(|line| line.to_vec()).collect(),
            Kind::Pooled | Kind::Bare => self.pooled().iter().map(|line| line.to_vec()).collect(),
            Kind::Solid => return Vec::new(),
        };
        let last = tiers.len().saturating_sub(1);
        let masked = |x: usize, y: usize| {
            layout.kind == Kind::Bare && (x == 0 || x == last) && (y == 0 || y == last)
        };
        let mut bits = Vec::with_capacity(tiers.len() * tiers.len());
        for (y, line) in (0_u32..).zip(&tiers) {
            for (x, &tier) in (0_u32..).zip(line) {
                if tier == Tier::Ground || masked(x as usize, y as usize) {
                    continue;
                }
                bits.push(Bit {
                    x: layout.offset + x * layout.pitch,
                    y: layout.offset + y * layout.pitch,
                    side: layout.bit,
                    tier,
                });
            }
        }
        bits
    }
}
