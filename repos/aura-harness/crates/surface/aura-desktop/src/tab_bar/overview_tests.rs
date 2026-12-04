//! The overview box: between the last numbered tab and `+`, hit where it
//! is drawn, its grid glyph inside it, and filled while the overview is
//! open.

// Quads sit on whole pixels, well inside an `f32`'s exact range.
#![allow(clippy::cast_precision_loss)]

use super::*;
use crate::geom::rgba;
use crate::scene::{Fill, Layers, Quad};
use crate::text::TextSystem;
use aura_ui_terminal::Theme;

fn model(tabs: usize, overview: bool) -> Model {
    Model {
        items: (1..=tabs)
            .map(|number| Item {
                label: number.to_string(),
                busy: false,
            })
            .collect(),
        front: 0,
        title: "AURA-HARNESS".to_string(),
        status: Vec::new(),
        x: 9.0,
        width: 1300.0,
        metrics: Metrics::new(14.0),
        palette: Palette::from_theme(&Theme::by_name("cyber")),
        overview,
    }
}

fn quads_of(model: &Model) -> (Bar, Vec<Quad>) {
    let mut bar = Bar::default();
    bar.update(model.clone(), None);
    let (mut text, mut out) = (TextSystem::new(), Layers::default());
    bar.quads(&mut text, &mut out);
    (bar, out.under)
}

fn inside(quad: &Quad, rect: Rectangle) -> bool {
    let (x, y) = (quad.x as f32, quad.y as f32);
    x >= rect.x
        && y >= rect.y
        && x + quad.w as f32 <= rect.x + rect.width
        && y + quad.h as f32 <= rect.y + rect.height
}

#[test]
fn the_overview_box_sits_after_the_last_tab_and_just_left_of_the_plus() {
    for tabs in [1, 3, 9] {
        let layout = Layout::of(&model(tabs, false));
        let last = layout.tabs[tabs - 1];
        let (overview, plus) = (layout.overview, layout.plus);
        assert!(overview.x > last.x + last.width, "{tabs}: after the tabs");
        assert!(overview.x + overview.width < plus.x, "{tabs}: before +");
        let gap = plus.x - (overview.x + overview.width);
        if let [first, second, ..] = layout.tabs[..] {
            let tab_gap = second.x - (first.x + first.width);
            assert!((gap - tab_gap).abs() <= 1.0, "the bar's one gap");
        }
        assert_eq!((overview.width, overview.y), (plus.width, plus.y));
        let middle = Point::new(overview.center_x(), overview.center_y());
        assert_eq!(layout.hit(middle), Some(Hit::Overview));
        assert_eq!(layout.rect(Hit::Overview), Some(overview));
    }
}

#[test]
fn the_overview_box_holds_four_squares_and_is_filled_while_open() {
    let closed = model(3, false);
    let (bar, quads) = quads_of(&closed);
    let rect = bar.layout.overview;
    let ink = rgba(closed.palette.muted);
    let strokes = quads
        .iter()
        .filter(|q| q.fill == Fill::Solid && q.color == ink && inside(q, rect))
        .count();
    assert_eq!(strokes, 16, "four outlined squares, four strokes each");
    let selection = rgba(closed.palette.selection);
    let filled = |quads: &[Quad]| {
        quads
            .iter()
            .any(|q| q.color == selection && q.w as f32 == rect.width && inside(q, rect))
    };
    assert!(!filled(&quads), "only the front tab is filled");

    let open = model(3, true);
    let (_, quads) = quads_of(&open);
    assert!(filled(&quads), "filled as the front tab is");
    let ink = rgba(open.palette.fg);
    assert!(quads.iter().any(|q| q.color == ink && inside(q, rect)));
}
