use super::*;
use crate::geom::Color;
use crate::style::token::*;
use crate::style::{Family, TextStyle, Weight};
use std::time::Duration;

#[test]
fn the_aura_theme_names_only_tokens_it_has() {
    let theme = theme();
    assert_eq!(theme.name, NAME);
    assert!(theme.check().is_empty(), "{:?}", theme.check());
}

#[test]
fn the_colours_are_the_style_guides_night_palette() {
    let theme = theme();
    let color = |token| theme.token::<Color>(token);
    let rgb = |hex: u32| {
        let [_, r, g, b] = hex.to_be_bytes();
        Some(Color::rgb(r, g, b))
    };
    let guide = [
        (COLOR_BACKGROUND, 0x19_19_19),
        (COLOR_SURFACE, 0x24_24_24),
        (COLOR_SURFACE_HOVER, 0x2e_2e_2e),
        (COLOR_SELECTION, 0x38_38_38),
        (COLOR_ON_SELECTION, 0xff_ff_ff),
        (COLOR_BORDER, 0x5a_5a_5a),
        (COLOR_TEXT, 0xf2_f2_f2),
        (TEXT_SECONDARY_TOKEN, 0xb3_b3_b3),
        (COLOR_TEXT_MUTED, 0x80_80_80),
        (COLOR_TEXT_FAINT, 0x5a_5a_5a),
        (COLOR_ACCENT, 0x01_f4_cb),
        (COLOR_ON_ACCENT, 0x19_19_19),
        (COLOR_SUCCESS, 0x01_f4_cb),
        (COLOR_WARNING, 0x01_f4_cb),
        (COLOR_ERROR, 0xe0_6c_75),
    ];
    for (token, hex) in guide {
        assert_eq!(color(token), rgb(hex), "{}", token.name());
    }
}

#[test]
fn every_role_sets_a_token_of_its_own() {
    let roles = Palette::CYBER.roles();
    for (at, (token, _)) in roles.iter().enumerate() {
        let mut later = roles.iter().skip(at + 1);
        assert!(later.all(|(other, _)| other != token), "{}", token.name());
    }
}

#[test]
fn a_palette_of_another_colour_type_keeps_the_same_roles() {
    let names = Palette {
        background: "bg",
        surface: "surface",
        hover: "hover",
        selected: "selected",
        line: "line",
        text_strong: "strong",
        text: "text",
        text_secondary: "secondary",
        text_muted: "muted",
        text_faint: "faint",
        accent: "accent",
        on_accent: "on-accent",
        success: "success",
        warning: "warning",
        error: "error",
    };
    let tokens: Vec<_> = names.roles().iter().map(|(token, _)| *token).collect();
    let cyber: Vec<_> = Palette::CYBER.roles().iter().map(|(t, _)| *t).collect();
    assert_eq!(tokens, cyber);
    assert!(names.roles().contains(&(COLOR_SELECTION, "selected")));
    assert!(names.roles().contains(&(COLOR_ON_SELECTION, "strong")));
}

#[test]
fn labels_are_geist_mono_and_body_text_is_inter_never_bold() {
    let scale = TypeScale {
        label: TextSize {
            size: 12.0,
            line: 1.2,
        },
        ui: TextSize {
            size: 14.0,
            line: 18.0 / 14.0,
        },
        prose: TextSize {
            size: 15.4,
            line: 20.0 / 15.4,
        },
    };
    let theme = theme().extend("px", &type_scale(&scale), &crate::StyleSheet::new());
    let style = |token| theme.token::<TextStyle>(token).unwrap_or_default();
    for token in [TYPE_LABEL, TYPE_HEADING, TYPE_CODE] {
        assert_eq!(style(token).family, Family::Mono, "{}", token.name());
        assert!((style(token).size - 12.0).abs() < f32::EPSILON);
    }
    for token in [TYPE_BODY, TYPE_PROSE] {
        assert_eq!(style(token).family, Family::Sans, "{}", token.name());
    }
    assert!((style(TYPE_PROSE).size - 15.4).abs() < f32::EPSILON);
    assert!(style(TYPE_HEADING).caps);
    for token in [TYPE_LABEL, TYPE_HEADING, TYPE_CODE, TYPE_BODY, TYPE_PROSE] {
        assert_eq!(style(token).weight, Weight::Regular);
    }
    assert_eq!((FONT_MONO, FONT_SANS), ("Geist Mono", "Inter"));
}

#[test]
fn a_window_counts_spacing_in_columns_with_three_pixel_corners() {
    let column = 8.4;
    let theme = theme().extend("px", &window_lengths(column), &crate::StyleSheet::new());
    let length = |token| theme.token::<f32>(token).unwrap_or(-1.0);
    let expected = [
        (SPACE_XS, 0.0),
        (SPACE_S, 8.4),
        (SPACE_M, 16.8),
        (SPACE_L, 33.6),
        (RADIUS_BUTTON, 3.0),
        (RADIUS_CARD, 3.0),
        (SIZE_MENU_MIN_WIDTH, 26.0 * 8.4),
    ];
    for (token, px) in expected {
        assert!((length(token) - px).abs() < 1e-4, "{}", token.name());
    }
}

#[test]
fn cells_are_square_cornered_and_the_motion_is_the_guides() {
    let theme = theme();
    assert_eq!(theme.token::<f32>(RADIUS_BUTTON), Some(0.0));
    assert_eq!(theme.token::<f32>(SIZE_MENU_MIN_WIDTH), Some(26.0));
    let duration = |token| theme.token::<Duration>(token);
    assert_eq!(duration(DURATION_FOLD), Some(Duration::from_millis(150)));
    assert_eq!(
        duration(DURATION_TOOLTIP_DELAY),
        Some(Duration::from_millis(600))
    );
    assert_eq!(duration(DURATION_COPIED), Some(Duration::from_secs(2)));
}
