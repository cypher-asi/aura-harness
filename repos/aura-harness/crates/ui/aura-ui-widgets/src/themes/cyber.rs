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
//! | Light gray  | #f2f2f2  | (242, 242, 242)| The chat: replies, titles over it       |
//! | Silver      | #b3b3b3  | (179, 179, 179)| Lists and side panels: what an item is  |
//! | Gray        | #808080  | (128, 128, 128)| What is said about it, and meta         |
//! | Dim gray    | #5a5a5a  | (90, 90, 90)   | Chrome: borders, rules, guides          |
//! | Graphite    | #191919  | (25, 25, 25)   | Background, around a dialog too         |
//! | Dark gray   | #242424  | (36, 36, 36)   | List cell, the user's messages, code    |
//! | Charcoal    | #2e2e2e  | (46, 46, 46)   | List cell under the pointer             |
//! | Slate       | #383838  | (56, 56, 56)   | Selected row, active tab                |
//! | Jet         | #000000  | (0, 0, 0)      | Selected text, on the accent fill       |

use super::{BorderStyle, Theme, ThemeColors};
use ratatui::style::Color;
use zui::kit::aura;

/// The terminal colour of an Aura colour. The colours are the style
/// guide's, kept once in the Aura theme (`zui::kit::aura`).
const fn term(color: zui::Color) -> Color {
    Color::Rgb(color.r, color.g, color.b)
}

// ============================================================================
// APPROVED COLOR CONSTANTS
// ============================================================================

/// Cyan/Green - Status glyphs, success (#01f4cb)
pub const CYAN: Color = term(aura::ACCENT);

/// Purple - Code block keywords only (#cb01f4)
pub const PURPLE: Color = term(aura::KEYWORD);

/// Red - Errors, danger (#e06c75)
pub const RED: Color = term(aura::ERROR);

/// White - Titles and emphasized text (#ffffff)
pub const WHITE: Color = Color::White;

/// Light gray - The chat's text: replies and the titles over it (#f2f2f2)
pub const LIGHT_GRAY: Color = term(aura::TEXT);

/// Silver - A list item's name or title, and side panels' text (#b3b3b3)
pub const SILVER: Color = term(aura::TEXT_SECONDARY);

/// Gray - What is said about an item, and meta: times, counts, ids
/// (#808080)
pub const GRAY: Color = term(aura::TEXT_MUTED);

/// Dim gray - Borders, markers and the footer (#5a5a5a)
pub const DIM_GRAY: Color = term(aura::LINE);

/// Graphite - Background (#191919)
pub const BLACK: Color = term(aura::BACKGROUND);

/// Dark gray - List cell, shaded messages (#242424)
pub const DARK_GRAY: Color = term(aura::SURFACE);

/// Charcoal - List cell under the pointer (#2e2e2e)
pub const GRAPHITE: Color = term(aura::HOVER);

/// Slate - Selected row and active tab (#383838)
pub const SLATE: Color = term(aura::SELECTED);

/// Jet - Text on selected text, over the accent (#000000). Exact RGB, not
/// `Color::Black`, which terminals remap.
pub const JET: Color = term(aura::ON_TEXT_SELECTION);

// ============================================================================
// THEME
// ============================================================================

/// Create the default cyber theme.
///
/// Text and chrome are five grays. Light gray is the chat, what you read
/// most. A list item has two tiers: silver for what it is (its name or
/// title), gray for what is said about it (its status, its task, who and
/// when). Side panels read in silver, a step under the chat. White is
/// only the user's own words and text on a selection fill. Gray is meta
/// too (a time, a count, an id, a prompt), in the terminal face. Dim
/// gray is chrome: borders, rules and guides, not sentences. Nothing is
/// bold. The green accent marks
/// status, the selected tab's border and a value that needs the eye.
/// Waiting and ready share it; the glyph tells them apart. Purple is
/// syntax keywords only, red is failure only.
#[must_use]
pub fn cyber_theme() -> Theme {
    Theme {
        name: "cyber".to_string(),
        mode: aura_ui::ThemeMode::Night,
        colors: ThemeColors {
            // Base colors
            background: BLACK, // #191919 - graphite
            foreground: WHITE, // #ffffff - white text
            text: LIGHT_GRAY,  // #f2f2f2 - content

            // Neutral emphasis. `secondary` is meta gray, as `muted` is;
            // silver is the lists' first tier (`list_primary`).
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
            on_text_selection: JET,  // #000000 - on the accent

            // Lists: what an item is, then what is said about it
            list_primary: SILVER, // #b3b3b3 - silver
            list_secondary: GRAY, // #808080 - gray

            // Code: keywords; the rest of the roles use the accent
            syntax_keyword: PURPLE, // #cb01f4 - purple
        },
        border_style: BorderStyle::Rounded,
        panel_borders: true,
        borders: aura_ui::PanelBorders::all(true),
        tab_style: aura_ui::TabStyle::Full,
        body_bottom_rule: false,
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
        assert_eq!(theme.colors.list_primary, SILVER);
        assert_eq!(theme.colors.list_secondary, GRAY);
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
