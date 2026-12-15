//! Generative avatars for members with no profile picture: the **rule
//! trace** of `docs/generative-avatars.md`. A member's displayed code or
//! name seeds eight generations of a one-row cellular automaton, laid on
//! an 8 by 8 grid of [`Tier`]s; small tiles and the terminal draw it
//! pooled to 4 by 4. The same member always gets the same grid, and the
//! human's is mirror-symmetric and drawn inverted.
//!
//! This module is pure data: it names the theme's grays ([`Shade`]) and
//! lays a tile out in whole pixels ([`Layout`]), and each front end maps
//! those onto its own colors and quads or cells.
//!
//! `scripts/avatar_gen.py` is the reference; where the doc and the
//! script disagree the script is right, and this module follows it (see
//! [`Layout`] for the one place that matters: rounding).

mod layout;
mod trace;
#[doc(hidden)]
pub mod vectors;

#[cfg(test)]
mod tests;

pub use layout::{Bit, Kind, Layout};

/// Cells a side of the full grid.
pub const SIDE: usize = 8;

/// Cells a side of the pooled grid.
pub const POOLED: usize = SIDE / 2;

/// The full grid, rows from the top, cells from the left.
pub type Grid = [[Tier; SIDE]; SIDE];

/// The pooled grid, rows from the top, cells from the left.
pub type PooledGrid = [[Tier; POOLED]; POOLED];

/// How strongly a cell of a trace is drawn, weakest first.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Tier {
    /// Off now and before: the tile's ground shows
    Ground,
    /// Off now, lit the generation before: an afterglow
    Dim,
    /// Lit now and before
    Mid,
    /// Lit now, not before (or in the first generation)
    Bright,
}

impl Tier {
    /// Whether the cell is lit: Bright or Mid.
    #[must_use]
    pub const fn is_lit(self) -> bool {
        matches!(self, Self::Mid | Self::Bright)
    }

    /// The tier's character in the doc's test grids: `.-o#`.
    #[must_use]
    pub const fn symbol(self) -> char {
        match self {
            Self::Ground => '.',
            Self::Dim => '-',
            Self::Mid => 'o',
            Self::Bright => '#',
        }
    }

    /// The tier a test grid's character stands for.
    #[must_use]
    pub const fn from_symbol(symbol: char) -> Option<Self> {
        match symbol {
            '.' => Some(Self::Ground),
            '-' => Some(Self::Dim),
            'o' => Some(Self::Mid),
            '#' => Some(Self::Bright),
            _ => None,
        }
    }
}

/// The theme's grays an avatar is drawn in, and nothing else: each front
/// end maps them onto its tokens of the same names, so day mode turns
/// every avatar over by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Shade {
    Background,
    Surface,
    Faint,
    Muted,
    Text,
}

/// The 1 px border round a full or pooled tile, agent or human.
pub const BORDER: Shade = Shade::Faint;

/// One member's avatar: their trace's 8 by 8 tiers and whether they are
/// the human.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Avatar {
    grid: Grid,
    human: bool,
}

impl Avatar {
    /// The avatar of `sender`, a header's code or name (`RUS405`, `RE36
    /// ↩`, `You`); `human` marks the signed-in user.
    #[must_use]
    pub fn of(sender: &str, human: bool) -> Self {
        Self {
            grid: trace::trace(sender, human).grid,
            human,
        }
    }

    /// The 8 by 8 tiers, corners always Ground.
    #[must_use]
    pub const fn grid(&self) -> &Grid {
        &self.grid
    }

    /// The tiers pooled to 4 by 4, as small tiles and the terminal draw.
    #[must_use]
    pub fn pooled(&self) -> PooledGrid {
        trace::pool(&self.grid)
    }

    /// Whether it is the human's: inverted and mirror-symmetric.
    #[must_use]
    pub const fn is_human(&self) -> bool {
        self.human
    }

    /// The tile's ground: `surface` for an agent, `text` for the human.
    #[must_use]
    pub const fn ground(&self) -> Shade {
        if self.human {
            Shade::Text
        } else {
            Shade::Surface
        }
    }

    /// The whole tile under 8 px, where no pattern reads: `muted` for an
    /// agent, `text` for the human.
    #[must_use]
    pub const fn solid(&self) -> Shade {
        if self.human {
            Shade::Text
        } else {
            Shade::Muted
        }
    }

    /// The gray a cell of `tier` is drawn in; Ground is the ground's.
    #[must_use]
    pub const fn shade(&self, tier: Tier) -> Shade {
        match (tier, self.human) {
            (Tier::Ground, _) => self.ground(),
            (Tier::Bright, false) => Shade::Text,
            (Tier::Bright, true) => Shade::Background,
            (Tier::Mid, false) | (Tier::Dim, true) => Shade::Muted,
            (Tier::Mid, true) | (Tier::Dim, false) => Shade::Faint,
        }
    }
}
