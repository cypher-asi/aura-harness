//! Theme struct definition and loading.
//!
//! [`Theme`] is the one place the UI's colors and visual choices come
//! from: widgets read its tokens and never name a color themselves. A
//! theme is picked from what the user chose ([`Theme::for_appearance`]);
//! another palette is one more file beside `cyber.rs` and `day.rs` and an
//! arm in [`Theme::by_name`], with no widget touched.

use aura_ui::{Appearance, BorderPanel, PanelBorders, TabStyle, ThemeMode};
use ratatui::style::Color;
use serde::{Deserialize, Serialize};

/// Terminal color theme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Theme {
    /// Theme name
    pub name: String,
    /// Whether the palette is light or dark
    pub mode: ThemeMode,
    /// Color palette
    pub colors: ThemeColors,
    /// Border style preference
    pub border_style: BorderStyle,
    /// Whether the panel being drawn draws its border lines; off, the
    /// lines are blank and the panel keeps its size. The renderer sets it
    /// for each panel from [`Self::borders`] ([`Self::for_panel`]); a
    /// theme not yet given to a panel holds the main panel's.
    pub panel_borders: bool,
    /// Whether each top-level panel draws its border lines, as the user
    /// chose
    pub borders: PanelBorders,
    /// How the panels' tabs are drawn, as the user chose
    pub tab_style: TabStyle,
    /// Whether a panel body whose borders are off keeps the line along
    /// its bottom: the main panel's, while sections sit under it in the
    /// same column, so the first of them keeps the rule on its top
    pub body_bottom_rule: bool,
    /// Whether to show icons
    pub show_icons: bool,
    /// Whether to animate spinners
    pub animate_spinners: bool,
    /// Whether to show timestamps
    pub show_timestamps: bool,
}

impl Theme {
    /// Create a new dark theme with the given name and colors.
    #[must_use]
    pub fn new(name: impl Into<String>, colors: ThemeColors) -> Self {
        Self {
            name: name.into(),
            mode: ThemeMode::Night,
            colors,
            border_style: BorderStyle::Rounded,
            panel_borders: true,
            borders: PanelBorders::all(true),
            tab_style: TabStyle::Full,
            body_bottom_rule: false,
            show_icons: true,
            animate_spinners: true,
            show_timestamps: true,
        }
    }

    /// The theme for what the user chose: the cyber palette at night, the
    /// day palette by day, with the panels' borders and tabs as chosen.
    #[must_use]
    pub fn for_appearance(appearance: &Appearance) -> Self {
        let theme = match appearance.mode {
            ThemeMode::Night => Self::cyber(),
            ThemeMode::Day => Self::day(),
        };
        theme
            .with_borders(appearance.borders)
            .with_tab_style(appearance.tab_style)
    }

    /// [`Self::for_appearance`], or the palette named `palette` when a run
    /// asked for one (`--theme matrix`), with the borders and tabs as
    /// chosen. A
    /// name that is a mode (`day`, `dark`) gives that mode's palette.
    #[must_use]
    pub fn chosen(appearance: &Appearance, palette: Option<&str>) -> Self {
        match palette {
            Some(name) => Self::by_name(name)
                .with_borders(appearance.borders)
                .with_tab_style(appearance.tab_style),
            None => Self::for_appearance(appearance),
        }
    }

    /// This theme as `panel` draws with it: its own border choice in
    /// [`Self::panel_borders`], and no bottom rule until the renderer
    /// asks for one.
    #[must_use]
    pub fn for_panel(&self, panel: BorderPanel) -> Self {
        Self {
            panel_borders: self.borders.of(panel),
            body_bottom_rule: false,
            ..self.clone()
        }
    }

    /// Whether empty cells must be filled with the theme's background: a
    /// light theme on a terminal whose own background is likely dark.
    #[must_use]
    pub fn fills_background(&self) -> bool {
        self.mode == ThemeMode::Day
    }

    /// Create the default cyber theme.
    #[must_use]
    pub fn cyber() -> Self {
        super::cyber::cyber_theme()
    }

    /// Create the light day theme.
    #[must_use]
    pub fn day() -> Self {
        super::day::day_theme()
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
                on_text_selection: super::JET,
                list_primary: Color::Rgb(168, 168, 168),
                list_secondary: Color::Rgb(136, 136, 136),
                syntax_keyword: super::PURPLE,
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
                on_text_selection: super::JET,
                list_primary: Color::Rgb(0, 170, 0),
                list_secondary: Color::Rgb(0, 128, 0),
                syntax_keyword: super::PURPLE,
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
                on_text_selection: super::JET,
                list_primary: Color::Rgb(176, 176, 196),
                list_secondary: Color::Rgb(136, 136, 136),
                syntax_keyword: super::PURPLE,
            },
        )
    }

    /// Get a theme by name: a palette (`cyber`, `day`, `matrix`,
    /// `synthwave`, `minimal`) or a mode (`night`, `dark`, `light`).
    #[must_use]
    pub fn by_name(name: &str) -> Self {
        match name.trim().to_lowercase().as_str() {
            "matrix" => Self::matrix(),
            "synthwave" => Self::synthwave(),
            "minimal" => Self::minimal(),
            "day" | "light" => Self::day(),
            // Default to cyber for night, dark and unknown themes
            _ => Self::cyber(),
        }
    }

    /// Set whether every panel draws its border lines.
    #[must_use]
    pub const fn with_panel_borders(self, on: bool) -> Self {
        self.with_borders(PanelBorders::all(on))
    }

    /// Set which panels draw their border lines; until it is given to a
    /// panel ([`Self::for_panel`]) the theme draws as the main panel.
    #[must_use]
    pub const fn with_borders(mut self, borders: PanelBorders) -> Self {
        self.borders = borders;
        self.panel_borders = borders.main;
        self
    }

    /// Set how the panels' tabs are drawn.
    #[must_use]
    pub const fn with_tab_style(mut self, style: TabStyle) -> Self {
        self.tab_style = style;
        self
    }

    /// Set whether a body with its borders off keeps its bottom line.
    #[must_use]
    pub const fn with_body_bottom_rule(mut self, on: bool) -> Self {
        self.body_bottom_rule = on;
        self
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
    /// Text on selected (highlighted) text, over the accent fill: what a
    /// drag or Ctrl+A picks out to copy (#000000 jet). See
    /// [`Self::text_selection`].
    pub on_text_selection: Color,
    /// A list item's first tier, what it is: its name or title, and the
    /// text of a side panel; a step under `text` (#b3b3b3 silver)
    pub list_primary: Color,
    /// A list item's second tier, what is said about it: its status, its
    /// task, who and when (#808080 gray)
    pub list_secondary: Color,
    /// Keywords and tags in highlighted code, the one hue beside the
    /// accent there (#cb01f4 purple)
    pub syntax_keyword: Color,
}

impl ThemeColors {
    /// The colors of selected (highlighted) text, fill then ink: the
    /// accent behind, [`Self::on_text_selection`] on it. Every view that
    /// shows a text selection draws it in these.
    #[must_use]
    pub const fn text_selection(&self) -> (Color, Color) {
        (self.success, self.on_text_selection)
    }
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
mod tests;
