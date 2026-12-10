//! The edge of a popup card, one character per border cell. A terminal
//! draws the rounded box characters ([`PopupEdge::fallback`]); a front end
//! that draws shapes itself (the desktop) writes [`PopupEdge::hosted`], a
//! private-use character, and paints a single border [`BORDER_WIDTH`]
//! thick flush with the cell's outer sides, its outer corners rounded to
//! [`CORNER_RADIUS`], the card's fill running right up to it and
//! following the curve. Both take one column, so a card's layout is the
//! same either way.

/// The first of the private-use characters that stand for a popup's
/// edge, one per [`PopupEdge::ALL`] entry. It stays clear of the icons
/// (from U+10F000) and of the desktop's turning chevrons and context ring
/// (from U+10FD00).
const FIRST_CODEPOINT: u32 = 0x10_FC00;

/// How thick a popup's border is, in pixels on a plain display at the
/// default font size; it scales with the panels' lines.
pub const BORDER_WIDTH: f32 = 1.0;

/// The radius of a popup's outer corners, in pixels on a plain display
/// at the default font size; it scales as [`BORDER_WIDTH`] does. The
/// card's fill follows the curve.
pub const CORNER_RADIUS: f32 = 3.0;

/// One border cell of a popup card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum PopupEdge {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

/// The outer sides of its cell an edge's border runs along.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct EdgeSides {
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
    pub left: bool,
}

impl PopupEdge {
    /// Every edge, in the order of their codepoints.
    pub const ALL: [Self; 8] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Right,
        Self::BottomRight,
        Self::Bottom,
        Self::BottomLeft,
        Self::Left,
    ];

    /// The rounded box character a terminal draws for the edge.
    #[must_use]
    pub const fn fallback(self) -> &'static str {
        match self {
            Self::TopLeft => "╭",
            Self::Top | Self::Bottom => "─",
            Self::TopRight => "╮",
            Self::Right | Self::Left => "│",
            Self::BottomRight => "╯",
            Self::BottomLeft => "╰",
        }
    }

    /// The private-use character a front end that draws the edge itself
    /// writes for it.
    #[must_use]
    pub const fn hosted(self) -> &'static str {
        match self {
            Self::TopLeft => "\u{10FC00}",
            Self::Top => "\u{10FC01}",
            Self::TopRight => "\u{10FC02}",
            Self::Right => "\u{10FC03}",
            Self::BottomRight => "\u{10FC04}",
            Self::Bottom => "\u{10FC05}",
            Self::BottomLeft => "\u{10FC06}",
            Self::Left => "\u{10FC07}",
        }
    }

    /// [`Self::hosted`] when `hosted`, else [`Self::fallback`].
    #[must_use]
    pub const fn glyph(self, hosted: bool) -> &'static str {
        if hosted {
            self.hosted()
        } else {
            self.fallback()
        }
    }

    /// The edge `c` stands for, when it is one's hosted character.
    #[must_use]
    pub fn from_char(c: char) -> Option<Self> {
        let index = u32::from(c).checked_sub(FIRST_CODEPOINT)?;
        Self::ALL.get(usize::try_from(index).ok()?).copied()
    }

    /// Whether the edge is one of the card's four corners.
    #[must_use]
    pub const fn is_corner(self) -> bool {
        matches!(
            self,
            Self::TopLeft | Self::TopRight | Self::BottomRight | Self::BottomLeft
        )
    }

    /// The outer sides of its cell the edge's border runs along: both
    /// of a corner's, one of a side's.
    #[must_use]
    pub const fn sides(self) -> EdgeSides {
        let (top, right, bottom, left) = match self {
            Self::TopLeft => (true, false, false, true),
            Self::Top => (true, false, false, false),
            Self::TopRight => (true, true, false, false),
            Self::Right => (false, true, false, false),
            Self::BottomRight => (false, true, true, false),
            Self::Bottom => (false, false, true, false),
            Self::BottomLeft => (false, false, true, true),
            Self::Left => (false, false, false, true),
        };
        EdgeSides {
            top,
            right,
            bottom,
            left,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icon::Icon;

    #[test]
    fn hosted_characters_round_trip_in_codepoint_order() {
        for (k, edge) in PopupEdge::ALL.into_iter().enumerate() {
            let mut chars = edge.hosted().chars();
            let c = chars.next().expect("one character");
            assert_eq!(chars.next(), None, "{edge:?}");
            assert_eq!(u32::from(c), FIRST_CODEPOINT + u32::try_from(k).unwrap());
            assert_eq!(PopupEdge::from_char(c), Some(edge));
        }
        assert_eq!(PopupEdge::from_char('╭'), None);
        assert_eq!(PopupEdge::from_char('\u{10FC08}'), None);
    }

    #[test]
    fn hosted_characters_stay_clear_of_the_icons() {
        for edge in PopupEdge::ALL {
            let c = edge.hosted().chars().next().unwrap();
            assert_eq!(Icon::from_char(c), None, "{edge:?}");
        }
        for icon in Icon::ALL {
            assert_eq!(PopupEdge::from_char(icon.codepoint()), None, "{icon:?}");
        }
    }

    #[test]
    fn fallbacks_are_the_rounded_box_one_column_each() {
        let glyphs: String = PopupEdge::ALL
            .iter()
            .map(|edge| edge.glyph(false))
            .collect();
        assert_eq!(glyphs, "╭─╮│╯─╰│");
        for edge in PopupEdge::ALL {
            assert_eq!(edge.fallback().chars().count(), 1);
            assert_eq!(edge.glyph(true), edge.hosted());
        }
    }

    #[test]
    fn corners_run_along_two_sides_and_sides_along_one() {
        let corner = PopupEdge::TopLeft.sides();
        assert!(corner.top && corner.left && !corner.right && !corner.bottom);
        let side = PopupEdge::Right.sides();
        assert_eq!(
            side,
            EdgeSides {
                right: true,
                ..EdgeSides::default()
            }
        );
        let bottom_right = PopupEdge::BottomRight.sides();
        assert!(bottom_right.bottom && bottom_right.right);
    }

    #[test]
    fn the_corners_are_the_edges_on_two_sides() {
        for edge in PopupEdge::ALL {
            let sides = edge.sides();
            let two = (sides.top || sides.bottom) && (sides.left || sides.right);
            assert_eq!(edge.is_corner(), two, "{edge:?}");
        }
    }
}
