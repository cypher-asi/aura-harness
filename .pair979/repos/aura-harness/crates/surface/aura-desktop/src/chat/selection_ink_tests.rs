//! A selection over the chat's text, as the window paints it: every
//! glyph under it, text, icons and spinners alike, in the selection's
//! ink on the accent, and nothing outside it changed.

use super::look::ChatColors;
use super::select::{ink_toward, lift_selected, Mark};
use super::tests::hosted;
use super::*;
use crate::chat::hits::SpotKind;
use crate::geom::Point;
use crate::grid::{Metrics, Palette};
use crate::scene::{CellPx, Fill, GlyphKind, Layers, Motion, Quad};
use crate::text::TextSystem;
use aura_ui_terminal::{Activity, App, Message, MessageRole, Theme};
use std::time::Instant;

const SHADE: [u8; 4] = [0, 255, 200, 255];
const INK: [u8; 4] = [0, 0, 0, 255];

fn mask(x0: f32, x1: f32, color: [u8; 4]) -> Quad {
    Quad {
        fill: Fill::Mask,
        ..Quad::solid(x0, 10.0, x1, 28.0, color).expect("a quad")
    }
}

#[test]
fn lifting_copies_the_shapes_on_a_shade_in_the_ink() {
    let shade = Quad::solid(0.0, 0.0, 100.0, 40.0, SHADE).expect("a shade");
    let icon = mask(10.0, 26.0, [150, 150, 150, 220]);
    let beside = mask(110.0, 126.0, [150, 150, 150, 255]);
    let fill = Quad::solid(0.0, 0.0, 60.0, 40.0, [40, 40, 40, 255]).expect("a fill");
    let image = Quad {
        fill: Fill::Image,
        ..mask(30.0, 50.0, [255; 4])
    };
    let spinner = Quad {
        color: [0; 4],
        motion: Motion::Glyph {
            kind: GlyphKind::Spinner(0),
            cell: CellPx::of(crate::geom::Rectangle::new(
                Point::new(60.0, 10.0),
                crate::geom::Size::new(9.0, 18.0),
            )),
            color: [0, 200, 255, 255],
            clip: None,
        },
        // Made opaque, then cleared, as `cells::held` makes it.
        ..Quad::solid(60.0, 10.0, 69.0, 28.0, [0, 0, 0, 255]).expect("a quad")
    };
    let under = [fill, icon, beside, image, spinner];
    let lifted = lift_selected(&under, &[shade], INK);
    assert_eq!(lifted.len(), 2, "the icon and the spinner: {lifted:?}");
    assert_eq!(
        lifted[0],
        Quad {
            color: [0, 0, 0, 220],
            ..icon
        },
        "its coverage kept"
    );
    let Motion::Glyph { color, .. } = lifted[1].motion else {
        panic!("the spinner keeps turning: {:?}", lifted[1]);
    };
    assert_eq!(color, INK, "and turns in the ink");
    assert!(
        lift_selected(&under, &[], INK).is_empty(),
        "nothing selected"
    );
}

#[test]
fn a_shimmering_glyph_on_a_shade_sweeps_in_the_ink() {
    let shade = Quad::solid(0.0, 0.0, 100.0, 40.0, SHADE).expect("a shade");
    let glyph = Quad {
        motion: Motion::Shimmer {
            index: 0,
            len: 4,
            base: [120, 120, 120, 255],
            hi: [240, 240, 240, 255],
        },
        ..mask(10.0, 18.0, [120, 120, 120, 255])
    };
    let mut over = [glyph];
    ink_toward(&mut over, &[shade], (INK, 1.0));
    assert_eq!(over[0].color, INK);
    assert_eq!(
        over[0].motion,
        Motion::Shimmer {
            index: 0,
            len: 4,
            base: INK,
            hi: INK
        },
        "each frame paints it in the ink"
    );
}

/// A user's message and a turn's steps, a thought and two tool calls
/// that failed, folded into a group whose rows hold its chevron, muted
/// and colored text.
fn steps() -> App {
    let mut app = App::new();
    app.add_message(Message::new(MessageRole::User, "look round"));
    let mut thought = Message::activity(Activity::thinking(), false);
    thought.update_activity(|activity| activity.finish("done"));
    app.add_message(thought);
    for (call, path) in [("c1", "a.rs"), ("c2", "b.rs")] {
        let input = format!("{{\"path\":\"{path}\"}}");
        let mut step = Message::activity(Activity::tool(call, "read_file", &input), false);
        step.update_activity(|activity| activity.finish("not found"));
        app.add_message(step);
    }
    hosted(&mut app);
    app
}

/// What paints, kept from frame to frame so atlas places match.
struct Paints {
    painter: ChatPainter,
    text: TextSystem,
}

/// `app`'s chat painted with `selection`, and its colors.
fn paint(app: &App, paints: &mut Paints, selection: Option<(Mark, Mark)>) -> (Layers, ChatColors) {
    let theme = Theme::by_name("cyber");
    let palette = Palette::from_theme(&theme);
    let colors = ChatColors::of(&theme, palette);
    let canvas = ChatCanvas {
        view: app.chat_view(),
        clip: app.chat_clip(),
        grid: GridCells::default(),
        colors,
        slide: 0.0,
        selection,
        hovered_link: None,
        hovered_plan: None,
        hovered_image: None,
        hovered_code: None,
        input: None,
        now: Instant::now(),
        edge: None,
    };
    let mut out = Layers::default();
    let metrics = (&mut paints.text, Metrics::new(14.0), palette);
    (paints.painter).paint(&canvas, metrics, Point::new(0.0, 0.0), &mut out);
    (out, colors)
}

/// The rows of the steps' block, as `(mark of its start, its text)`.
fn rows(paints: &Paints) -> Vec<(Mark, String)> {
    let mut rows = Vec::new();
    for (block, spots) in paints.painter.painted_spots() {
        for spot in spots {
            if let SpotKind::Cells {
                element,
                part,
                text,
                ..
            } = &spot.kind
            {
                let mark = Mark {
                    block,
                    element: *element,
                    part: *part,
                    byte: 0,
                };
                rows.push((mark, text.to_string()));
            }
        }
    }
    rows
}

fn centre_on(quad: &Quad, shades: &[Quad]) -> bool {
    let (x, y) = (
        quad.x + i32::try_from(quad.w / 2).unwrap_or(0),
        quad.y + i32::try_from(quad.h / 2).unwrap_or(0),
    );
    shades
        .iter()
        .any(|s| s.x <= x && x < s.right() && s.y <= y && y < s.bottom())
}

/// The selection's fills: the accent fills `lit` has that `plain` has not.
fn shades(lit: &Layers, plain: &Layers, colors: ChatColors) -> Vec<Quad> {
    (lit.under.iter())
        .filter(|q| q.fill == Fill::Solid && q.color == colors.accent && !plain.under.contains(q))
        .copied()
        .collect()
}

fn is_ink(quad: &Quad) -> bool {
    quad.fill == Fill::Mask || matches!(quad.motion, Motion::Glyph { .. })
}

#[test]
fn selected_steps_show_their_text_and_icons_in_the_ink() {
    let app = steps();
    let mut paints = Paints {
        painter: ChatPainter::default(),
        text: TextSystem::new(),
    };
    let (plain, _) = paint(&app, &mut paints, None);
    let rows = rows(&paints);
    // The steps fold into one group: its headline and its count.
    assert!(rows.len() >= 2, "the group's rows: {rows:?}");
    let (first, _) = rows[0].clone();
    let (last, text) = rows[rows.len() - 1].clone();
    let last = Mark {
        byte: text.len(),
        ..last
    };
    let (lit, colors) = paint(&app, &mut paints, Some((first, last)));
    let shades = shades(&lit, &plain, colors);
    assert!(!shades.is_empty(), "the selection is drawn");
    let ink = colors.selected_text;
    let icons: Vec<&Quad> = (lit.under.iter())
        .filter(|q| is_ink(q) && centre_on(q, &shades))
        .collect();
    assert!(!icons.is_empty(), "the rows' icons are under the selection");
    for icon in icons {
        let lifted = (lit.over.iter()).any(|q| {
            (q.x, q.y, q.u, q.v) == (icon.x, icon.y, icon.u, icon.v) && q.color[..3] == ink[..3]
        });
        assert!(lifted, "{icon:?} is drawn in the ink over the selection");
    }
    let glyphs: Vec<&Quad> = (lit.over.iter())
        .filter(|q| q.fill == Fill::Mask && centre_on(q, &shades))
        .collect();
    assert!(glyphs.len() > 10, "the rows' text: {}", glyphs.len());
    for glyph in glyphs {
        assert_eq!(glyph.color[..3], ink[..3], "{glyph:?} reads on the accent");
    }
}

#[test]
fn a_row_selected_from_its_middle_inks_only_what_is_selected() {
    let app = steps();
    let mut paints = Paints {
        painter: ChatPainter::default(),
        text: TextSystem::new(),
    };
    let (plain, _) = paint(&app, &mut paints, None);
    let (row, text) = rows(&paints)[0].clone();
    let middle = (text.len() / 2..text.len())
        .find(|&at| text.is_char_boundary(at))
        .unwrap_or(text.len());
    let from = Mark {
        byte: middle,
        ..row
    };
    let to = Mark {
        byte: text.len(),
        ..row
    };
    let (lit, colors) = paint(&app, &mut paints, Some((from, to)));
    let shades = shades(&lit, &plain, colors);
    assert!(!shades.is_empty(), "the selection is drawn");
    // Inking recolors the glyphs where they are; lifting adds after them.
    let (kept, _) = lit.over.split_at(plain.over.len());
    let mut unchanged = 0;
    for (now, was) in kept.iter().zip(&plain.over) {
        if centre_on(now, &shades) {
            assert_eq!(now.color[..3], colors.selected_text[..3], "{now:?}");
        } else {
            assert_eq!(now, was, "outside the selection it keeps its look");
            unchanged += 1;
        }
    }
    let y = shades[0].y + i32::try_from(shades[0].h / 2).unwrap_or(0);
    assert!(unchanged > 0, "not every glyph is selected");
    let before_start = (kept.iter().zip(&plain.over))
        .filter(|(q, was)| q.y <= y && y < q.bottom() && q.x < shades[0].x && q == was)
        .count();
    assert!(
        before_start > 0,
        "glyphs left of the start keep their colors"
    );
}
