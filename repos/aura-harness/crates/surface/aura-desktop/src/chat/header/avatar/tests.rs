//! The avatar's quads against the doc's test vectors, at every step of
//! the size ladder and every side from 1 to 120 px.

use super::*;
use crate::grid::Palette;
use aura_ui::avatar::vectors::{Vector, VECTORS};
use aura_ui::avatar::{Tier, POOLED};
use aura_ui_terminal::Theme;

pub(in crate::chat) fn colors_of(theme: &str) -> ChatColors {
    let theme = Theme::by_name(theme);
    ChatColors::of(&theme, Palette::from_theme(&theme))
}

/// How many quads a tile draws under its bits: border and ground, or
/// the ground alone.
const fn grounds(kind: Kind) -> usize {
    match kind {
        Kind::Full | Kind::Pooled => 2,
        Kind::Bare | Kind::Solid => 1,
    }
}

/// The grid `quads` draw for `avatar` in a tile `side` pixels square at
/// `origin`, read back from where each bit sits and its color, in the
/// vectors' `.-o#`.
pub(in crate::chat) fn drawn_grid(
    quads: &[Quad],
    (avatar, side): (&Avatar, u32),
    origin: (i32, i32),
    colors: &ChatColors,
) -> Vec<String> {
    let layout = Layout::of(side);
    let cells = usize::try_from(layout.cells).unwrap();
    let mut grid = vec![vec!['.'; cells]; cells];
    let pitch = i32::try_from(layout.pitch).unwrap();
    let offset = i32::try_from(layout.offset).unwrap();
    for quad in quads.iter().skip(grounds(layout.kind)) {
        assert_eq!((quad.w, quad.h), (layout.bit, layout.bit), "{side} px");
        assert_eq!(quad.radius, 0, "bits are square");
        let x = usize::try_from((quad.x - origin.0 - offset) / pitch).unwrap();
        let y = usize::try_from((quad.y - origin.1 - offset) / pitch).unwrap();
        let tier = [Tier::Dim, Tier::Mid, Tier::Bright]
            .into_iter()
            .find(|tier| color(avatar.shade(*tier), colors) == quad.color)
            .unwrap_or_else(|| panic!("{:?} is no tier's color", quad.color));
        grid[y][x] = tier.symbol();
    }
    grid.into_iter().map(String::from_iter).collect()
}

/// `rows` with the corner cells Ground, as a bare tile draws them.
fn bare(rows: &[&str; POOLED]) -> Vec<String> {
    let mut grid: Vec<Vec<char>> = rows.iter().map(|row| row.chars().collect()).collect();
    for (y, x) in [
        (0, 0),
        (0, POOLED - 1),
        (POOLED - 1, 0),
        (POOLED - 1, POOLED - 1),
    ] {
        grid[y][x] = '.';
    }
    grid.into_iter().map(String::from_iter).collect()
}

fn expected(vector: &Vector, kind: Kind) -> Vec<String> {
    match kind {
        Kind::Full => vector.grid.iter().map(ToString::to_string).collect(),
        Kind::Pooled => vector.pooled.iter().map(ToString::to_string).collect(),
        Kind::Bare => bare(&vector.pooled),
        Kind::Solid => Vec::new(),
    }
}

#[test]
fn every_size_step_draws_the_docs_test_grids() {
    let colors = colors_of("cyber");
    let steps = [
        (104, Kind::Full),
        (52, Kind::Full),
        (36, Kind::Full),
        (28, Kind::Full),
        (20, Kind::Pooled),
        (16, Kind::Pooled),
        (12, Kind::Bare),
        (6, Kind::Solid),
    ];
    for vector in VECTORS {
        let avatar = vector.avatar();
        for (side, kind) in steps {
            let drawn = quads(&avatar, (100.0, 40.0), side, &colors);
            let grid = drawn_grid(&drawn, (&avatar, side), (100, 40), &colors);
            let name = vector.sender;
            assert_eq!(grid, expected(&vector, kind), "{name} at {side} px");
            let ground = &drawn[grounds(kind) - 1];
            let want = if kind == Kind::Solid {
                avatar.solid()
            } else {
                avatar.ground()
            };
            assert_eq!(ground.color, color(want, &colors), "{name} at {side} px");
            assert!(ground.radius > 0, "{name} at {side} px: rounded");
        }
    }
}

#[test]
fn a_bordered_tile_is_a_faint_rounded_square_with_the_ground_a_pixel_inside() {
    let colors = colors_of("cyber");
    let avatar = Vector::of("RUS404").unwrap().avatar();
    for (side, radius, inner) in [(36, 8, 7), (20, 4, 4)] {
        let drawn = quads(&avatar, (0.0, 0.0), side, &colors);
        let (border, ground) = (&drawn[0], &drawn[1]);
        assert_eq!(border.color, colors.faint);
        assert_eq!((border.x, border.w, border.radius), (0, side, radius));
        assert_eq!(ground.radius, inner, "{side} px");
        assert_eq!(ground.color, colors.surface, "an agent's ground");
        assert_eq!((ground.x, ground.w), (1, side - 2), "a 1 px border");
    }
}

#[test]
fn under_8_px_a_tile_is_solid_and_still_tells_the_human_apart() {
    let colors = colors_of("cyber");
    let agent = Avatar::of("RUS404", false);
    let human = Avatar::of("n3o", true);
    for side in 1..8 {
        let (a, h) = (
            quads(&agent, (0.0, 0.0), side, &colors),
            quads(&human, (0.0, 0.0), side, &colors),
        );
        assert_eq!((a.len(), h.len()), (1, 1), "{side} px: one quad");
        assert_eq!(a[0].color, colors.muted, "{side} px");
        assert_eq!(h[0].color, colors.text, "{side} px");
        assert_eq!((a[0].w, a[0].h), (side, side));
    }
}

#[test]
fn the_human_is_a_light_tile_with_dark_bits_and_agents_the_other_way() {
    let colors = colors_of("cyber");
    let lit = |avatar: &Avatar| {
        let drawn = quads(avatar, (0.0, 0.0), 36, &colors);
        let ground = drawn[1].color;
        let bright = color(avatar.shade(Tier::Bright), &colors);
        (ground, bright)
    };
    assert_eq!(
        lit(&Avatar::of("RUS405", false)),
        (colors.surface, colors.text)
    );
    assert_eq!(
        lit(&Avatar::of("n3o", true)),
        (colors.text, colors.background)
    );
}

/// Every quad inside the tile at `origin`, and every bit's corner pixels'
/// centres inside the ground's rounded square.
fn assert_inside(drawn: &[Quad], (side, kind): (u32, Kind), name: &str) {
    let side_px = i32::try_from(side).unwrap();
    for quad in drawn {
        let (w, h) = (
            i32::try_from(quad.w).unwrap(),
            i32::try_from(quad.h).unwrap(),
        );
        assert!(
            quad.x >= 0 && quad.y >= 0 && quad.x + w <= side_px && quad.y + h <= side_px,
            "{name} at {side} px: {quad:?} outside the tile"
        );
    }
    let ground = &drawn[grounds(kind) - 1];
    let (lo, hi) = (
        f64::from(ground.x),
        f64::from(ground.x) + f64::from(ground.w),
    );
    let r = f64::from(ground.radius);
    let inside = |px: f64, py: f64| {
        let cx = px.clamp(lo + r, hi - r);
        let cy = py.clamp(lo + r, hi - r);
        (px - cx).powi(2) + (py - cy).powi(2) <= r * r + 1e-9
    };
    for quad in drawn.iter().skip(grounds(kind)) {
        let (x0, y0) = (f64::from(quad.x) + 0.5, f64::from(quad.y) + 0.5);
        let (x1, y1) = (x0 + f64::from(quad.w) - 1.0, y0 + f64::from(quad.h) - 1.0);
        for (px, py) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
            assert!(
                inside(px, py),
                "{name} at {side} px: {quad:?} pokes out of the ground"
            );
        }
    }
}

#[test]
fn no_square_draws_outside_the_tile_at_any_side_to_120() {
    let colors = colors_of("cyber");
    let mut avatars: Vec<(String, Avatar)> = VECTORS
        .iter()
        .map(|vector| (vector.sender.to_string(), vector.avatar()))
        .collect();
    for n in 0..60 {
        avatars.push((format!("RUS{n}"), Avatar::of(&format!("RUS{n}"), false)));
        avatars.push((format!("user{n}"), Avatar::of(&format!("user{n}"), true)));
    }
    for (name, avatar) in &avatars {
        for side in 1..=120 {
            let drawn = quads(avatar, (0.0, 0.0), side, &colors);
            assert_inside(&drawn, (side, Layout::of(side).kind), name);
        }
    }
}

#[test]
fn only_the_five_chat_grays_paint_an_avatar_by_night_and_by_day() {
    for theme in ["cyber", "day"] {
        let colors = colors_of(theme);
        let grays = [
            colors.background,
            colors.surface,
            colors.faint,
            colors.muted,
            colors.text,
        ];
        for vector in VECTORS {
            for side in [104, 36, 20, 12, 6] {
                for quad in quads(&vector.avatar(), (0.0, 0.0), side, &colors) {
                    assert!(
                        grays.contains(&quad.color),
                        "{theme}: {} at {side} px drew {:?}",
                        vector.sender,
                        quad.color
                    );
                }
            }
        }
    }
    // By day the grays turn over, so the agent's ground is light.
    let (night, day) = (colors_of("cyber"), colors_of("day"));
    assert_ne!(night.surface, day.surface);
    assert!(day.surface[0] > day.text[0], "a light ground by day");
}
