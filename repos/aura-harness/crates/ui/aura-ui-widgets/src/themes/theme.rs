//! Theme struct definition and loading.

use ratatui::style::Color;
use serde::{Deserialize, Serialize};

/// Terminal color theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    /// Theme name
    pub name: String,
    /// Color palette
    pub colors: ThemeColors,
    /// Border style preference
    pub border_style: BorderStyle,
    /// Whether to show icons
    pub show_icons: bool,
    /// Whether to animate spinners
    pub animate_spinners: bool,
    /// Whether to show timestamps
    pub show_timestamps: bool,
}

impl Theme {
    /// Create a new theme with the given name and colors.
    #[must_use]
    pub fn new(name: impl Into<String>, colors: ThemeColors) -> Self {
        Self {
            name: name.into(),
            colors,
            border_style: BorderStyle::Rounded,
            show_icons: true,
            animate_spinners: true,
            show_timestamps: true,
        }
    }

    /// Create the default cyber theme.
    #[must_use]
    pub fn cyber() -> Self {
        super::cyber::cyber_theme()
    }

    /// Create a minimal theme.
    #[must_use]
    pub fn minimal() -> Self {
        Self::new(
            "minimal",
            ThemeColors {
                background: Color::Rgb(26, 26, 26),
                foreground: Color::White,
                text: Color::Rgb(210, 210, 210),
                primary: Color::White,
                secondary: Color::Rgb(136, 136, 136),
                success: Color::Green,
                warning: Color::Green,
                error: Color::Red,
                pending: Color::Rgb(136, 136, 136),
                muted: Color::Rgb(136, 136, 136),
                faint: Color::Rgb(90, 90, 90),
                surface: Color::Rgb(38, 38, 38),
                surface_hover: Color::Rgb(52, 52, 52),
                selection: Color::White,
                on_selection: Color::Rgb(26, 26, 26),
                list_primary: Color::Rgb(168, 168, 168),
                list_secondary: Color::Rgb(136, 136, 136),
            },
        )
    }

    /// Create a matrix green theme.
    #[must_use]
    pub fn matrix() -> Self {
        Self::new(
            "matrix",
            ThemeColors {
                background: Color::Black,
                foreground: Color::Rgb(0, 255, 0),
                text: Color::Rgb(0, 200, 0),
                primary: Color::Rgb(0, 255, 0),
                secondary: Color::Rgb(0, 128, 0),
                success: Color::Rgb(0, 255, 0),
                warning: Color::Rgb(0, 255, 0),
                error: Color::Rgb(200, 0, 0),
                pending: Color::Rgb(0, 180, 0),
                muted: Color::Rgb(0, 100, 0),
                faint: Color::Rgb(0, 70, 0),
                surface: Color::Rgb(0, 20, 0),
                surface_hover: Color::Rgb(0, 36, 0),
                selection: Color::Rgb(0, 255, 0),
                on_selection: Color::Black,
                list_primary: Color::Rgb(0, 170, 0),
                list_secondary: Color::Rgb(0, 128, 0),
            },
        )
    }

    /// Create a synthwave theme.
    #[must_use]
    pub fn synthwave() -> Self {
        Self::new(
            "synthwave",
            ThemeColors {
                background: Color::Rgb(26, 26, 46),
                foreground: Color::White,
                text: Color::Rgb(220, 220, 232),
                primary: Color::Rgb(255, 46, 151), // hot pink
                secondary: Color::Rgb(136, 136, 136),
                success: Color::Rgb(57, 255, 20), // neon green
                warning: Color::Rgb(57, 255, 20),
                error: Color::Rgb(255, 20, 147),    // deep pink
                pending: Color::Rgb(180, 100, 255), // lavender
                muted: Color::Rgb(136, 136, 136),
                faint: Color::Rgb(84, 84, 120),
                surface: Color::Rgb(38, 38, 64),
                surface_hover: Color::Rgb(52, 52, 84),
                selection: Color::Rgb(255, 46, 151),
                on_selection: Color::Rgb(26, 26, 46),
                list_primary: Color::Rgb(176, 176, 196),
                list_secondary: Color::Rgb(136, 136, 136),
            },
        )
    }

    /// Get a theme by name.
    #[must_use]
    pub fn by_name(name: &str) -> Self {
        match name.to_lowercase().as_str() {
            "matrix" => Self::matrix(),
            "synthwave" => Self::synthwave(),
            "minimal" => Self::minimal(),
            // Default to cyber for unknown themes
            _ => Self::cyber(),
        }
    }

    /// Set the border style.
    #[must_use]
    pub const fn with_border_style(mut self, style: BorderStyle) -> Self {
        self.border_style = style;
        self
    }

    /// Set whether to show timestamps.
    #[must_use]
    pub const fn with_timestamps(mut self, show: bool) -> Self {
        self.show_timestamps = show;
        self
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::cyber()
    }
}

/// Color palette for a theme.
///
/// # Approved Colors (Cyber Theme)
///
/// | Color       | Hex Code | Usage                              |
/// |-------------|----------|------------------------------------|
/// | Cyan/Green  | #01f4cb  | The accent: status, the selected tab |
/// | Red         | #e06c75  | Failures                           |
/// | White       | #ffffff  | The user's words, text on a fill   |
/// | Light gray  | #f2f2f2  | The chat: replies, titles over it  |
/// | Silver      | #b3b3b3  | Lists, side panels: what it is     |
/// | Gray        | #808080  | What is said about it; meta        |
/// | Dim gray    | #5a5a5a  | Chrome: borders, rules, guides     |
/// | Graphite    | #191919  | Background, around a dialog too    |
/// | Dark gray   | #242424  | List cell, shaded messages         |
/// | Charcoal    | #2e2e2e  | List cell under the pointer        |
/// | Slate       | #383838  | Selected row, active tab           |
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeColors {
    /// Background color, of the screen around an open dialog too
    /// (#191919 graphite)
    pub background: Color,
    /// Foreground/primary text color (#ffffff white)
    pub foreground: Color,
    /// The chat's text: replies, and the titles of what opens over it
    /// (#f2f2f2 light gray)
    pub text: Color,
    /// The user's own words, and text on a selection fill (#ffffff white)
    pub primary: Color,
    /// Meta text, the same job as `muted` (#808080 gray). Not a separate
    /// shade.
    pub secondary: Color,
    /// The accent: status glyphs and the selected tab's border (#01f4cb)
    pub success: Color,
    /// The accent, same as `success`. Waiting and ready share it.
    pub warning: Color,
    /// Error/danger color - red (#e06c75)
    pub error: Color,
    /// Pending state color (#ffffff white)
    pub pending: Color,
    /// Muted text color - gray (#808080)
    pub muted: Color,
    /// Borders, step markers, the footer and finished items, a step
    /// below `muted` (#5a5a5a dim gray)
    pub faint: Color,
    /// Background of a list cell and of the user's messages (#242424)
    pub surface: Color,
    /// Background of a list cell under the pointer (#2e2e2e)
    pub surface_hover: Color,
    /// Background of the selected list row and the active tab (#383838)
    pub selection: Color,
    /// Text on the selected list row (#ffffff white)
    pub on_selection: Color,
    /// A list item's first tier, what it is: its name or title, and the
    /// text of a side panel; a step under `text` (#b3b3b3 silver)
    pub list_primary: Color,
    /// A list item's second tier, what is said about it: its status, its
    /// task, who and when (#808080 gray)
    pub list_secondary: Color,
}

/// Border style for UI elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BorderStyle {
    /// Single line borders: ┌─┐
    Plain,
    /// Double line borders: ╔═╗
    Double,
    /// Rounded corners: ╭─╮
    #[default]
    Rounded,
    /// Heavy borders: ┏━┓
    Heavy,
    /// ASCII only: +-+
    Ascii,
}

impl BorderStyle {
    /// Get the ratatui border type.
    #[must_use]
    pub const fn to_border_type(self) -> ratatui::widgets::BorderType {
        match self {
            Self::Plain | Self::Ascii => ratatui::widgets::BorderType::Plain,
            Self::Double => ratatui::widgets::BorderType::Double,
            Self::Rounded => ratatui::widgets::BorderType::Rounded,
            Self::Heavy => ratatui::widgets::BorderType::Thick,
        }
    }
}

#[cfg(test)]
mod tests {
    /// The relative luminance of `color` (WCAG 2), for an RGB color or a
    /// named one ratatui draws as a known RGB.
    fn luminance(color: Color) -> f64 {
        let (r, g, b) = match color {
            Color::Rgb(r, g, b) => (r, g, b),
            Color::White => (255, 255, 255),
            Color::Black => (0, 0, 0),
            other => panic!("no RGB for {other:?}"),
        };
        let channel = |c: u8| {
            let c = f64::from(c) / 255.0;
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
    }

    fn contrast(a: Color, b: Color) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn a_list_reads_in_two_tiers_a_step_under_the_chat_in_every_theme() {
        for theme in [
            Theme::cyber(),
            Theme::minimal(),
            Theme::matrix(),
            Theme::synthwave(),
        ] {
            let colors = &theme.colors;
            for (what, bg) in [
                ("background", colors.background),
                ("hover", colors.surface_hover),
            ] {
                let first = contrast(colors.list_primary, bg);
                assert!(first >= 4.5, "{}: {first:.1}:1 on {what}", theme.name);
                let second = contrast(colors.list_secondary, bg);
                assert!(second >= 3.0, "{}: {second:.1}:1 on {what}", theme.name);
            }
            for (lower, upper, what) in [
                (colors.list_secondary, colors.list_primary, "second tier"),
                (colors.list_primary, colors.text, "first tier"),
                (colors.text, colors.foreground, "chat"),
            ] {
                assert!(
                    luminance(lower) < luminance(upper),
                    "{}: the {what} a step down",
                    theme.name
                );
            }
            assert_eq!(colors.warning, colors.success, "{}", theme.name);
        }
        let cyber = Theme::cyber().colors;
        assert_eq!(cyber.list_primary, Color::Rgb(179, 179, 179));
        assert_eq!(cyber.list_secondary, cyber.muted);
    }

    use super::*;

    #[test]
    fn test_theme_creation() {
        let theme = Theme::cyber();
        assert_eq!(theme.name, "cyber");
    }

    #[test]
    fn test_theme_by_name() {
        let theme = Theme::by_name("matrix");
        assert_eq!(theme.name, "matrix");

        let theme = Theme::by_name("unknown");
        assert_eq!(theme.name, "cyber"); // defaults to cyber
    }

    #[test]
    fn test_border_style_conversion() {
        let style = BorderStyle::Rounded;
        let _border_type = style.to_border_type();
    }

    #[test]
    fn test_theme_builder_methods() {
        let theme = Theme::cyber()
            .with_border_style(BorderStyle::Double)
            .with_timestamps(false);

        assert_eq!(theme.border_style, BorderStyle::Double);
        assert!(!theme.show_timestamps);
    }

    // ========================================================================
    // Additional Theme Tests
    // ========================================================================

    #[test]
    fn test_all_named_themes() {
        let cyber = Theme::by_name("cyber");
        let matrix = Theme::by_name("matrix");
        let synthwave = Theme::by_name("synthwave");
        let minimal = Theme::by_name("minimal");

        assert_eq!(cyber.name, "cyber");
        assert_eq!(matrix.name, "matrix");
        assert_eq!(synthwave.name, "synthwave");
        assert_eq!(minimal.name, "minimal");
    }

    #[test]
    fn test_theme_case_insensitive() {
        let theme1 = Theme::by_name("MATRIX");
        let theme2 = Theme::by_name("Matrix");
        let theme3 = Theme::by_name("matrix");

        assert_eq!(theme1.name, "matrix");
        assert_eq!(theme2.name, "matrix");
        assert_eq!(theme3.name, "matrix");
    }

    #[test]
    fn test_theme_default() {
        let theme = Theme::default();
        assert_eq!(theme.name, "cyber");
    }

    #[test]
    fn test_all_border_styles() {
        let plain = BorderStyle::Plain;
        let double = BorderStyle::Double;
        let rounded = BorderStyle::Rounded;
        let heavy = BorderStyle::Heavy;
        let ascii = BorderStyle::Ascii;

        // Just verify they convert without panicking
        let _ = plain.to_border_type();
        let _ = double.to_border_type();
        let _ = rounded.to_border_type();
        let _ = heavy.to_border_type();
        let _ = ascii.to_border_type();
    }

    #[test]
    fn test_theme_colors_are_set() {
        let theme = Theme::cyber();

        // Verify all colors are non-default (not black for everything)
        // This is a basic sanity check
        assert_ne!(theme.colors.primary, theme.colors.error);
        assert_ne!(theme.colors.success, theme.colors.error);
    }

    #[test]
    fn test_custom_theme() {
        let colors = ThemeColors {
            background: Color::Black,
            foreground: Color::White,
            text: Color::Gray,
            primary: Color::Blue,
            secondary: Color::Cyan,
            success: Color::Green,
            warning: Color::Yellow,
            error: Color::Red,
            pending: Color::Magenta,
            muted: Color::Gray,
            faint: Color::DarkGray,
            surface: Color::DarkGray,
            surface_hover: Color::Gray,
            selection: Color::LightBlue,
            on_selection: Color::Black,
            list_primary: Color::Gray,
            list_secondary: Color::DarkGray,
        };

        let theme = Theme::new("custom", colors);
        assert_eq!(theme.name, "custom");
        assert!(theme.show_icons);
        assert!(theme.animate_spinners);
        assert!(theme.show_timestamps);
    }

    #[test]
    fn test_matrix_theme_is_green() {
        let theme = Theme::matrix();
        // Matrix theme should have green colors
        match theme.colors.primary {
            Color::Rgb(r, g, b) => {
                // Green should be the dominant color
                assert!(g > r && g > b);
            }
            _ => panic!("Expected RGB color for matrix theme"),
        }
    }

    #[test]
    fn test_synthwave_has_distinct_colors() {
        let theme = Theme::synthwave();
        // Synthwave should have distinct primary and secondary colors
        assert_ne!(theme.colors.primary, theme.colors.secondary);
    }

    #[test]
    fn test_border_style_default() {
        let style = BorderStyle::default();
        assert_eq!(style, BorderStyle::Rounded);
    }

    #[test]
    fn test_switch_theme_changes_colors() {
        let cyber = Theme::cyber();
        let matrix = Theme::matrix();
        assert_ne!(cyber.colors.primary, matrix.colors.primary);
        assert_ne!(cyber.colors.background, matrix.colors.background);
    }

    #[test]
    fn test_switch_theme_preserves_builder_settings() {
        let theme = Theme::matrix()
            .with_border_style(BorderStyle::Heavy)
            .with_timestamps(false);
        assert_eq!(theme.name, "matrix");
        assert_eq!(theme.border_style, BorderStyle::Heavy);
        assert!(!theme.show_timestamps);
    }

    #[test]
    fn test_all_themes_have_distinct_names() {
        let names: Vec<String> = ["cyber", "matrix", "synthwave", "minimal"]
            .iter()
            .map(|n| Theme::by_name(n).name)
            .collect();
        let unique: std::collections::HashSet<&str> =
            names.iter().map(std::string::String::as_str).collect();
        assert_eq!(names.len(), unique.len());
    }

    #[test]
    fn test_minimal_theme_colors() {
        let theme = Theme::minimal();
        assert_eq!(theme.colors.foreground, Color::White);
        assert_eq!(theme.colors.success, Color::Green);
        assert_eq!(theme.colors.error, Color::Red);
    }

    #[test]
    fn test_border_style_roundtrip_serde() {
        let styles = [
            BorderStyle::Plain,
            BorderStyle::Double,
            BorderStyle::Rounded,
            BorderStyle::Heavy,
            BorderStyle::Ascii,
        ];
        for style in styles {
            let json = serde_json::to_string(&style).unwrap();
            let back: BorderStyle = serde_json::from_str(&json).unwrap();
            assert_eq!(style, back);
        }
    }
}
