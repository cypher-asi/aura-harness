//! Default cyber theme: graphite neutrals with one green accent.
//!
//! # Approved Color Palette
//!
//! | Color       | Hex Code | RGB            | Usage                                   |
//! |-------------|----------|----------------|-----------------------------------------|
//! | Cyan/Green  | #01f4cb  | (1, 244, 203)  | The accent: status, and what was blue   |
//! | Purple      | #cb01f4  | (203, 1, 244)  | Code block keywords only                |
//! | Red         | #e06c75  | (224, 108, 117)| Failures                                |
//! | White       | #ffffff  | (255, 255, 255)| The user's words, text on a selection   |
//! | Light gray  | #f2f2f2  | (242, 242, 242)| Content: item lines, replies, titles    |
//! | Gray        | #808080  | (128, 128, 128)| Meta: times, counts, ids, prompts       |
//! | Dim gray    | #5a5a5a  | (90, 90, 90)   | Chrome: borders, rules, guides          |
//! | Graphite    | #191919  | (25, 25, 25)   | Background, around a dialog too         |
//! | Dark gray   | #242424  | (36, 36, 36)   | List cell, the user's messages, code    |
//! | Charcoal    | #2e2e2e  | (46, 46, 46)   | List cell under the pointer             |
//! | Slate       | #383838  | (56, 56, 56)   | Selected row, active tab                |

use super::{BorderStyle, Theme, ThemeColors};
use ratatui::style::Color;

// ============================================================================
// APPROVED COLOR CONSTANTS
// ============================================================================

/// Cyan/Green - Status glyphs, success (#01f4cb)
pub const CYAN: Color = Color::Rgb(1, 244, 203);

/// Purple - Code block keywords only (#cb01f4)
pub const PURPLE: Color = Color::Rgb(203, 1, 244);

/// Red - Errors, danger (#e06c75)
pub const RED: Color = Color::Rgb(224, 108, 117);

/// White - Titles and emphasized text (#ffffff)
pub const WHITE: Color = Color::White;

/// Light gray - Content text: item lines, replies, titles (#f2f2f2)
pub const LIGHT_GRAY: Color = Color::Rgb(242, 242, 242);

/// Gray - Meta text: times, counts, ids, prompts (#808080)
pub const GRAY: Color = Color::Rgb(128, 128, 128);

/// Dim gray - Borders, markers and the footer (#5a5a5a)
pub const DIM_GRAY: Color = Color::Rgb(90, 90, 90);

/// Graphite - Background (#191919)
pub const BLACK: Color = Color::Rgb(25, 25, 25);

/// Dark gray - List cell, shaded messages (#242424)
pub const DARK_GRAY: Color = Color::Rgb(36, 36, 36);

/// Charcoal - List cell under the pointer (#2e2e2e)
pub const GRAPHITE: Color = Color::Rgb(46, 46, 46);

/// Slate - Selected row and active tab (#383838)
pub const SLATE: Color = Color::Rgb(56, 56, 56);

// ============================================================================
// THEME
// ============================================================================

/// Create the default cyber theme.
///
/// Text and chrome are four grays. Content gray is what you read: both
/// lines of a panel item, replies and titles. White is only the user's
/// own words and text on a selection fill. Meta gray is information
/// about a thing (a time, a count, an id, a prompt), in the terminal
/// face. Dim gray is chrome: borders, rules and guides, not sentences.
/// Nothing is bold. The green accent marks status, the selected tab's
/// border and a value that needs the eye. Waiting and ready share it;
/// the glyph tells them apart. Purple is syntax keywords only, red is
/// failure only.
#[must_use]
pub fn cyber_theme() -> Theme {
    Theme {
        name: "cyber".to_string(),
        colors: ThemeColors {
            // Base colors
            background: BLACK, // #191919 - graphite
            foreground: WHITE, // #ffffff - white text
            text: LIGHT_GRAY,  // #f2f2f2 - content

            // Neutral emphasis. `secondary` is meta gray: silver is not a
            // text step.
            primary: WHITE,  // #ffffff - the user's words, text on a fill
            secondary: GRAY, // #808080 - meta, same job as `muted`

            // Semantic colors. Waiting uses the accent, as ready does.
            success: CYAN,  // #01f4cb - the accent
            warning: CYAN,  // #01f4cb - the accent, not a second hue
            error: RED,     // #e06c75 - failures
            pending: WHITE, // #ffffff - pending states

            // Muted text and borders
            muted: GRAY,     // #808080 - gray
            faint: DIM_GRAY, // #5a5a5a - dim gray

            // List cells
            surface: DARK_GRAY,      // #242424 - dark gray
            surface_hover: GRAPHITE, // #2e2e2e - charcoal
            selection: SLATE,        // #383838 - slate
            on_selection: WHITE,     // #ffffff - white

            // Lists
            list_primary: LIGHT_GRAY, // #f2f2f2 - the content gray
        },
        border_style: BorderStyle::Rounded,
        show_icons: true,
        animate_spinners: true,
        show_timestamps: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cyber_theme() {
        let theme = cyber_theme();
        assert_eq!(theme.name, "cyber");
        assert_eq!(theme.colors.primary, WHITE);
        assert_eq!(theme.colors.success, CYAN);
        assert_eq!(theme.colors.error, RED);
        assert_eq!(theme.colors.secondary, GRAY);
        assert_eq!(theme.colors.warning, CYAN);
        assert_eq!(theme.colors.list_primary, LIGHT_GRAY);
        assert_eq!(theme.colors.pending, WHITE);
        assert_eq!(theme.colors.selection, SLATE);
        assert_eq!(theme.colors.on_selection, WHITE);
    }

    #[test]
    fn test_color_constants() {
        assert_eq!(CYAN, Color::Rgb(1, 244, 203));
        assert_eq!(PURPLE, Color::Rgb(203, 1, 244));
        assert_eq!(RED, Color::Rgb(224, 108, 117));
    }
}
