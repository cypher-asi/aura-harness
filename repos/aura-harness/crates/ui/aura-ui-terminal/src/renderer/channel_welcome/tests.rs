//! The banner font, and the banner and welcome fitting the chat.

use super::font::{self, Size};
use super::subzero;
use super::*;
use ratatui::style::Modifier;

/// Slugs of every shape a channel can have: short, digits, hyphens, and
/// the longest a slug may be (40 characters).
const SLUGS: &[&str] = &[
    "a",
    "aura",
    "zode-2",
    "web-site-relaunch",
    "q3-2026-planning-and-budget-review-hq",
    "abcdefghijklmnopqrstuvwxyz0123456789-xyz",
];

#[test]
fn the_font_draws_every_character_a_slug_can_hold() {
    let all = "abcdefghijklmnopqrstuvwxyz0123456789-";
    assert!(font::draws(all));
    assert!(font::draws("AURA"), "either case");
    assert!(!font::draws("a_b"));
    assert!(!font::draws(""));
    for size in [Size::Large, Size::Small] {
        let rows = font::render(all, size).unwrap();
        assert_eq!(rows.len(), size.rows());
        for row in &rows {
            assert_eq!(row.chars().count(), size.width(all), "{row:?}");
        }
    }
    assert_eq!(font::render("a#", Size::Large), None);
}

#[test]
fn a_large_banner_draws_square_pixels_two_cells_wide() {
    assert_eq!(
        font::render("a-", Size::Large).unwrap(),
        [
            "  ██          ",
            "██  ██        ",
            "██████  ██████",
            "██  ██        ",
            "██  ██        ",
        ]
    );
    assert_eq!(Size::Large.width("aura"), 30);
}

#[test]
fn a_small_banner_draws_two_pixel_rows_a_cell() {
    assert_eq!(
        font::render("a", Size::Small).unwrap(),
        ["▄▀▄", "█▀█", "▀ ▀"]
    );
    assert_eq!(Size::Small.width("aura"), 15);
}

/// The user's sample of the Sub-Zero style, every row's trailing blanks
/// cut.
const WILDER_WORLD: &str = r#" __     __     __     __         _____     ______     ______        __     __     ______     ______     __         _____
/\ \  _ \ \   /\ \   /\ \       /\  __-.  /\  ___\   /\  == \      /\ \  _ \ \   /\  __ \   /\  == \   /\ \       /\  __-.
\ \ \/ ".\ \  \ \ \  \ \ \____  \ \ \/\ \ \ \  __\   \ \  __<      \ \ \/ ".\ \  \ \ \/\ \  \ \  __<   \ \ \____  \ \ \/\ \
 \ \__/".~\_\  \ \_\  \ \_____\  \ \____-  \ \_____\  \ \_\ \_\     \ \__/".~\_\  \ \_____\  \ \_\ \_\  \ \_____\  \ \____-
  \/_/   \/_/   \/_/   \/_____/   \/____/   \/_____/   \/_/ /_/      \/_/   \/_/   \/_____/   \/_/ /_/   \/_____/   \/____/"#;

#[test]
fn wilder_world_draws_exactly_as_the_sample() {
    let rows = subzero::render("wilder world").unwrap();
    let sample: Vec<&str> = WILDER_WORLD.lines().map(str::trim_end).collect();
    assert_eq!(rows, sample);
    assert_eq!(
        subzero::render("WILDER WORLD").unwrap(),
        sample,
        "either case"
    );
}

#[test]
fn every_slug_character_has_a_sub_zero_glyph_five_rows_tall() {
    let all = "abcdefghijklmnopqrstuvwxyz0123456789-";
    assert!(subzero::draws(all));
    assert!(!subzero::draws("a_b") && !subzero::draws(""));
    for c in all.chars() {
        let (_, glyph) = subzero::glyphs()
            .iter()
            .find(|(known, _)| *known == c)
            .unwrap_or_else(|| panic!("no glyph for {c:?}"));
        assert_eq!(glyph.len(), subzero::ROWS);
        let wide = glyph[0].chars().count();
        assert!((7..=14).contains(&wide), "{c:?} is {wide} wide");
        for row in glyph {
            assert_eq!(row.chars().count(), wide, "{c:?}: {row:?}");
            assert!(row.is_ascii(), "{c:?}: plain ASCII");
        }
        assert!(glyph.iter().any(|row| !row.trim().is_empty()), "{c:?}");
    }
    let rows = subzero::render(all).unwrap();
    assert_eq!(rows.len(), subzero::ROWS);
    assert_eq!(
        subzero::width(all),
        rows.iter().map(|row| row.chars().count()).max()
    );
}

#[test]
fn each_step_of_the_ladder_is_taken_as_the_room_shrinks() {
    let wide = subzero::width("aura").unwrap();
    assert_eq!(wide, 43);
    // Sub-Zero while it fits, five rows of slanted strokes.
    let Banner::Art(rows) = fit_banner("aura", wide, 5) else {
        panic!("art")
    };
    assert_eq!(rows, subzero::render("aura").unwrap());
    // A column too few: the large block font, then the small one.
    let Banner::Art(rows) = fit_banner("aura", wide - 1, 5) else {
        panic!("art")
    };
    assert_eq!(rows, font::render("aura", Size::Large).unwrap());
    let Banner::Art(rows) = fit_banner("aura", 29, 5) else {
        panic!("art")
    };
    assert_eq!(rows, font::render("aura", Size::Small).unwrap());
    // Four rows are too few for both five-row sizes.
    let Banner::Art(rows) = fit_banner("aura", 200, 4) else {
        panic!("art")
    };
    assert_eq!(rows, font::render("aura", Size::Small).unwrap());
    // A hyphenated slug breaks after its hyphens, then reads plain.
    let slug = "web-site-relaunch";
    assert!(matches!(
        fit_banner(slug, subzero::width(slug).unwrap(), 5),
        Banner::Art(rows) if rows == subzero::render(slug).unwrap()
    ));
    let Banner::Art(rows) = fit_banner(slug, 40, 20) else {
        panic!("broken")
    };
    assert_eq!(rows.len(), 7, "two small lines a blank row apart");
    assert_eq!(
        fit_banner(slug, 20, 20),
        Banner::Plain("#web-site-relaunch".to_string())
    );
}

#[test]
fn the_banner_takes_the_biggest_form_that_fits() {
    assert!(matches!(fit_banner("aura", 30, 5), Banner::Art(rows) if rows.len() == 5));
    // A column too narrow, or a row too few, for the large one.
    assert!(matches!(fit_banner("aura", 29, 5), Banner::Art(rows) if rows.len() == 3));
    assert!(matches!(fit_banner("aura", 80, 4), Banner::Art(rows) if rows.len() == 3));
    // Too narrow for one small line: broken after the hyphens.
    let Banner::Art(rows) = fit_banner("web-site-relaunch", 40, 20) else {
        panic!("expected a broken banner");
    };
    assert_eq!(rows.len(), 3 + 1 + 3, "{rows:#?}");
    assert_eq!(rows[3], "", "the lines a blank row apart");
    assert_eq!(rows[0].chars().count(), Size::Small.width("web-site-"));
    // Too narrow for any art, too short, or a character the font lacks.
    assert_eq!(
        fit_banner("aura", 14, 20),
        Banner::Plain("#aura".to_string())
    );
    assert_eq!(
        fit_banner("aura", 80, 2),
        Banner::Plain("#aura".to_string())
    );
    assert_eq!(fit_banner("a_b", 80, 20), Banner::Plain("#a_b".to_string()));
}

#[test]
fn a_slug_too_long_for_three_lines_is_plain_and_cut_to_fit() {
    let slug = SLUGS[5];
    assert!(matches!(fit_banner(slug, 60, 30), Banner::Plain(_)));
    assert_eq!(plain("relaunch", 6), "#rela…");
    assert_eq!(plain("relaunch", 1), "…");
    assert_eq!(plain("relaunch", 0), "");
}

#[test]
fn no_banner_is_ever_wider_or_taller_than_its_room() {
    for slug in SLUGS {
        for width in 0..=120 {
            for height in [0, 1, 2, 3, 4, 5, 7, 11, 30] {
                let banner = fit_banner(slug, width, height);
                let rows: Vec<String> = match banner {
                    Banner::Art(rows) => {
                        assert!(rows.len() <= height, "{slug} {width}x{height}");
                        rows
                    }
                    Banner::Plain(text) => vec![text],
                };
                for row in rows {
                    assert!(
                        row.chars().count() <= width,
                        "{slug} at {width}x{height}: {row:?}"
                    );
                }
            }
        }
    }
}

fn welcome() -> ChannelWelcome {
    ChannelWelcome {
        slug: "aura".to_string(),
        paragraphs: vec![
            "Welcome to #aura.".to_string(),
            "Tell me what you need.".into(),
        ],
        hint: "Mention a member with @CODE.".to_string(),
    }
}

#[test]
fn the_welcome_wraps_to_the_width_with_its_hint_last() {
    let theme = Theme::cyber();
    let lines = welcome_lines(&welcome(), 12, Measure::GRID, &theme);
    let texts: Vec<String> = lines.iter().map(ToString::to_string).collect();
    assert!(
        texts.iter().all(|line| line.chars().count() <= 12),
        "{texts:?}"
    );
    assert_eq!(texts[0], "Welcome to");
    let hint = Style::default().fg(theme.colors.muted);
    assert_eq!(lines.last().unwrap().spans[0].style, hint, "{texts:?}");
    let blanks = texts.iter().filter(|line| line.is_empty()).count();
    assert_eq!(blanks, 2, "a blank row after each paragraph: {texts:?}");
}

#[test]
fn the_welcome_wraps_as_its_face_sets_prose() {
    #[allow(clippy::cast_precision_loss)]
    fn half(text: &str, _: Modifier) -> f32 {
        text.chars().count() as f32 / 2.0
    }

    let theme = Theme::cyber();
    let measure = Measure::prose(Some(half), &theme);
    let lines = welcome_lines(&welcome(), 12, measure, &theme);
    assert_eq!(lines[0].to_string(), "Welcome to #aura.", "{lines:?}");
}
