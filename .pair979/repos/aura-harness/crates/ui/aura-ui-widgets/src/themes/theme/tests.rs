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
fn every_theme_selects_text_in_its_accent_with_black_ink() {
    let themes = [
        Theme::cyber(),
        Theme::day(),
        Theme::matrix(),
        Theme::synthwave(),
        Theme::minimal(),
    ];
    for theme in themes {
        let colors = &theme.colors;
        assert_eq!(
            colors.text_selection(),
            (colors.success, colors.on_text_selection),
            "{}",
            theme.name
        );
        assert_eq!(
            colors.on_text_selection,
            crate::themes::JET,
            "{}",
            theme.name
        );
    }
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
        on_text_selection: Color::Black,
        list_primary: Color::Gray,
        list_secondary: Color::DarkGray,
        syntax_keyword: Color::Magenta,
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

#[test]
fn the_appearance_picks_the_palette_and_the_borders() {
    let night = Theme::for_appearance(&Appearance::default());
    assert_eq!(night, Theme::cyber());
    assert!(!night.fills_background());

    let day = Theme::for_appearance(&Appearance {
        mode: ThemeMode::Day,
        borders: PanelBorders::all(false),
        tab_style: TabStyle::Borderless,
        icon_font: false,
    });
    assert_eq!(day.name, "day");
    assert_eq!(day.tab_style, TabStyle::Borderless);
    assert_eq!(night.tab_style, TabStyle::Full);
    assert_eq!(day.mode, ThemeMode::Day);
    assert!(!day.panel_borders);
    assert!(day.fills_background());
}

#[test]
fn each_panel_draws_with_its_own_border_choice() {
    let borders = PanelBorders::all(true)
        .with(BorderPanel::Left, false)
        .with(BorderPanel::Side, false);
    let theme = Theme::for_appearance(&Appearance {
        borders,
        ..Appearance::default()
    });
    assert_eq!(theme.borders, borders);
    assert!(theme.panel_borders, "a theme not yet given out is main's");
    let ruled = theme.clone().with_body_bottom_rule(true);
    for panel in BorderPanel::ALL {
        let drawn = ruled.for_panel(panel);
        assert_eq!(drawn.panel_borders, borders.of(panel), "{panel:?}");
        assert_eq!(drawn.borders, borders, "{panel:?} keeps the choice");
        assert!(!drawn.body_bottom_rule, "{panel:?} asks for its own rule");
    }
    assert_eq!(
        Theme::cyber().with_panel_borders(false).borders,
        PanelBorders::all(false)
    );
}

#[test]
fn a_named_palette_wins_over_the_mode_but_keeps_the_borders() {
    let appearance = Appearance {
        mode: ThemeMode::Day,
        borders: PanelBorders::all(true).with(BorderPanel::Main, false),
        tab_style: TabStyle::Bottom,
        icon_font: false,
    };
    let matrix = Theme::chosen(&appearance, Some("matrix"));
    assert_eq!(matrix.name, "matrix");
    assert_eq!(matrix.tab_style, TabStyle::Bottom, "the tabs are kept too");
    assert_eq!(Theme::chosen(&appearance, None).tab_style, TabStyle::Bottom);
    assert!(!matrix.panel_borders);
    assert_eq!(matrix.borders, appearance.borders);
    assert_eq!(Theme::chosen(&appearance, None).name, "day");
}

#[test]
fn mode_words_name_the_mode_palettes() {
    for (name, expected) in [
        ("day", "day"),
        ("Light", "day"),
        ("night", "cyber"),
        ("dark", "cyber"),
    ] {
        assert_eq!(Theme::by_name(name).name, expected, "{name}");
    }
}

#[test]
fn the_day_palette_reads_on_its_page() {
    let theme = Theme::day();
    let colors = &theme.colors;
    for (what, bg) in [
        ("background", colors.background),
        ("surface", colors.surface),
        ("hover", colors.surface_hover),
    ] {
        for (role, fg) in [
            ("foreground", colors.foreground),
            ("text", colors.text),
            ("list_primary", colors.list_primary),
        ] {
            let ratio = contrast(fg, bg);
            assert!(ratio >= 4.5, "{role}: {ratio:.1}:1 on {what}");
        }
        let meta = contrast(colors.list_secondary, bg);
        assert!(meta >= 3.0, "list_secondary: {meta:.1}:1 on {what}");
        let accent = contrast(colors.success, bg);
        assert!(accent >= 3.0, "accent: {accent:.1}:1 on {what}");
    }
    let on_fill = contrast(colors.on_selection, colors.selection);
    assert!(on_fill >= 4.5, "selection text: {on_fill:.1}:1");
    // Tiers run the other way by day: each step down is lighter.
    for (lower, upper, what) in [
        (colors.list_secondary, colors.list_primary, "second tier"),
        (colors.list_primary, colors.text, "first tier"),
        (colors.text, colors.foreground, "chat"),
    ] {
        assert!(
            luminance(lower) > luminance(upper),
            "the {what} a step down"
        );
    }
    assert!(luminance(colors.background) > luminance(colors.surface));
    assert_eq!(colors.warning, colors.success);
}
