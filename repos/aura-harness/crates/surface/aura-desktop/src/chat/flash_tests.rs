//! The flash on the block a HISTORY jump landed on, as the window paints
//! it: the accent behind the block's text and its glyphs inked dark,
//! whole for one `FOLD`, fading over the next, gone at `JUMP_FLASH`.
//! Images keep their own colors.

use super::select::ink_toward;
use super::tests::hosted;
use super::*;
use crate::geom::Point;
use crate::grid::{Metrics, Palette};
use crate::scene::{Fill, Layers, Quad};
use crate::text::TextSystem;
use aura_ui_terminal::design::{FOLD, JUMP_FLASH};
use aura_ui_terminal::view::chat::{ChatFlash, HostedChat};
use aura_ui_terminal::{App, Message, MessageRole, Theme};
use std::time::Instant;

/// A short chat, the user's message first, drawn with it hosted.
fn chat() -> App {
    let mut app = App::new();
    app.add_message(Message::new(
        MessageRole::User,
        "Kick off the footer work, and check the privacy link too",
    ));
    app.add_message(Message::new(
        MessageRole::Assistant,
        "On it: reading the footer first.",
    ));
    hosted(&mut app);
    app
}

/// What paints: the painter and its fonts.
struct Paints {
    painter: ChatPainter,
    text: TextSystem,
}

impl Paints {
    fn new() -> Self {
        Self {
            painter: ChatPainter::default(),
            text: TextSystem::new(),
        }
    }
}

/// `view`, of `app`, painted at `now`, and the chat's colors.
fn paint_at(
    (app, view): (&App, &HostedChat),
    paints: &mut Paints,
    now: Instant,
) -> (Layers, ChatColors) {
    let theme = Theme::by_name("cyber");
    let palette = Palette::from_theme(&theme);
    let colors = ChatColors::of(&theme, palette);
    let canvas = ChatCanvas {
        view: Some(view),
        clip: app.chat_clip(),
        grid: GridCells::default(),
        colors,
        slide: 0.0,
        selection: None,
        hovered_link: None,
        hovered_plan: None,
        hovered_image: None,
        hovered_code: None,
        input: None,
        now,
        edge: None,
    };
    let mut out = Layers::default();
    let metrics = Metrics::new(14.0);
    let origin = Point::new(0.0, 0.0);
    (paints.painter).paint(
        &canvas,
        (&mut paints.text, metrics, palette),
        origin,
        &mut out,
    );
    (out, colors)
}

/// The view of `app` with its first block flashing from `started`.
fn flashing(app: &App, started: Instant) -> HostedChat {
    let mut view = app.chat_view().expect("hosted").clone();
    let block = view.doc.blocks[0].id;
    view.flash = Some(ChatFlash { block, started });
    view
}

/// The flash's band: a solid quad in the accent's color, any alpha.
fn band(out: &Layers, colors: ChatColors) -> Option<Quad> {
    (out.under.iter())
        .find(|quad| quad.fill == Fill::Solid && quad.color[..3] == colors.accent[..3])
        .copied()
}

/// Glyphs in the selected text's ink.
fn inked(out: &Layers, colors: ChatColors) -> usize {
    (out.over.iter())
        .filter(|quad| quad.fill == Fill::Mask && quad.color[..3] == colors.selected_text[..3])
        .count()
}

fn centre_in(quad: &Quad, band: &Quad) -> bool {
    let edges = |q: &Quad| {
        let (x, y) = (i64::from(q.x), i64::from(q.y));
        (x, y, x + i64::from(q.w), y + i64::from(q.h))
    };
    let (x0, y0, x1, y1) = edges(quad);
    let (left, top, right, bottom) = edges(band);
    let (x, y) = ((x0 + x1) / 2, (y0 + y1) / 2);
    (left..right).contains(&x) && (top..bottom).contains(&y)
}

#[test]
fn a_jump_flashes_its_block_in_the_accent_with_dark_ink() {
    let app = chat();
    let mut paints = Paints::new();
    let still = app.chat_view().expect("hosted").clone();
    let start = Instant::now();
    let (before, colors) = paint_at((&app, &still), &mut paints, start);
    assert!(band(&before, colors).is_none(), "no flash before the jump");

    let (out, _) = paint_at((&app, &flashing(&app, start)), &mut paints, start);
    let lit = band(&out, colors).expect("the accent behind the block");
    assert_eq!(lit.color[3], 255, "whole at first");
    let on_band: Vec<&Quad> = (out.over.iter())
        .filter(|quad| quad.fill == Fill::Mask && centre_in(quad, &lit))
        .collect();
    assert!(
        on_band.len() > 20,
        "the name, time and text: {}",
        on_band.len()
    );
    assert!(
        on_band
            .iter()
            .all(|quad| quad.color[..3] == colors.selected_text[..3]),
        "every glyph on it reads dark"
    );
    assert!(inked(&out, colors) > inked(&before, colors));
}

#[test]
fn the_flash_fades_and_is_gone_after_jump_flash() {
    let app = chat();
    let mut paints = Paints::new();
    let start = Instant::now();
    let view = flashing(&app, start);
    let (held, colors) = paint_at((&app, &view), &mut paints, start + FOLD / 2);
    assert_eq!(band(&held, colors).map(|quad| quad.color[3]), Some(255));

    let (fading, _) = paint_at((&app, &view), &mut paints, start + FOLD + FOLD / 2);
    let alpha = band(&fading, colors).expect("still there").color[3];
    assert!(alpha > 0 && alpha < 255, "fading: {alpha}");

    let (gone, _) = paint_at((&app, &view), &mut paints, start + JUMP_FLASH);
    let still = app.chat_view().expect("hosted");
    let (plain, _) = paint_at((&app, still), &mut paints, start);
    assert!(band(&gone, colors).is_none(), "the band is gone");
    assert_eq!(gone, plain, "the block looks as it did");
}

#[test]
fn the_flash_inks_glyphs_but_leaves_images_in_their_colors() {
    let band = Quad::solid(0.0, 0.0, 100.0, 40.0, [0, 255, 200, 255]).unwrap();
    let glyph = Quad {
        fill: Fill::Mask,
        ..Quad::solid(10.0, 10.0, 18.0, 28.0, [240, 240, 240, 200]).unwrap()
    };
    let image = Quad {
        fill: Fill::Image,
        ..Quad::solid(30.0, 5.0, 60.0, 35.0, [255, 255, 255, 255]).unwrap()
    };
    let picture = Quad {
        fill: Fill::Picture,
        ..image
    };
    let mut over = vec![glyph, image, picture];
    ink_toward(&mut over, &[band], ([0, 0, 0, 255], 1.0));
    assert_eq!(over[0].color, [0, 0, 0, 200], "inked, its coverage kept");
    assert_eq!(over[1], image, "an image keeps its colors");
    assert_eq!(over[2], picture);

    let mut halfway = vec![glyph];
    ink_toward(&mut halfway, &[band], ([0, 0, 0, 255], 0.5));
    assert_eq!(
        halfway[0].color,
        [120, 120, 120, 200],
        "part way to the ink"
    );
}
