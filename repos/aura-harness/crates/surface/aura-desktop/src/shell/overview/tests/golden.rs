//! The overview's look, pinned in pixel goldens (`crate::golden`): the
//! row at rest with placeholders, the front one large, the pointer on
//! `+` and on a desktop behind, the front mid-glide, and the zoom half
//! open. Drawn from a fixed row, a made-up live desktop and the tab bar,
//! on a fixed clock. The `+` card is hovered just as a desktop is: the
//! same ring round it, and the card itself unchanged.

use super::super::compose::Look;
use super::super::layout::Spot;
use super::super::Overview;
use crate::geom::{rgba, Point, Rectangle, Size};
use crate::golden::check_pixels;
use crate::grid::{Metrics, Palette};
use crate::scene::{Quad, Scene};
use crate::tab_bar::{Bar, Item, Model};
use aura_ui_terminal::Theme;
use std::collections::BTreeSet;

const WIDTH: f32 = 1320.0;
const HEIGHT: f32 = 860.0;

fn palette() -> Palette {
    Palette::from_theme(&Theme::by_name("cyber"))
}

fn bar(metrics: Metrics, front: usize) -> Bar {
    let mut bar = Bar::default();
    let model = Model {
        items: (1..=3)
            .map(|number| Item {
                label: number.to_string(),
                busy: false,
            })
            .collect(),
        front,
        title: "AURA-HARNESS / AGENT01".to_string(),
        x: 9.0,
        width: WIDTH - 18.0,
        metrics,
        palette: palette(),
        overview: true,
    };
    bar.update(model, None);
    bar
}

/// A desktop as last painted: its page and a few boxes.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn live() -> Scene {
    let palette = palette();
    let mut scene = Scene::default();
    scene.begin(WIDTH as u32, HEIGHT as u32, rgba(palette.bg));
    for (index, color) in [palette.accent, palette.muted, palette.selection]
        .into_iter()
        .enumerate()
    {
        let top = 80.0 + index as f32 * 200.0;
        scene
            .quads
            .extend(Quad::solid(60.0, top, 900.0, top + 140.0, rgba(color)));
    }
    scene
}

/// What a frame is drawn for.
struct Case {
    name: &'static str,
    front: usize,
    open: f32,
    at: f32,
    hover: Option<Spot>,
}

const REST: Case = Case {
    name: "overview-rest",
    front: 0,
    open: 1.0,
    at: 0.0,
    hover: None,
};

const HOVER_NEW: Case = Case {
    name: "overview-hover-new",
    hover: Some(Spot::New),
    ..REST
};

const HOVER_DESKTOP: Case = Case {
    name: "overview-hover-desktop",
    hover: Some(Spot::Desktop(2)),
    ..REST
};

/// A frame as the CPU rasterizer paints it.
struct Drawn {
    /// RGBA, a row at a time
    pixels: Vec<u8>,
    size: (u32, u32),
    /// Where the `+` card is
    new: Rectangle,
}

fn draw(case: &Case) -> Drawn {
    let metrics = Metrics::new(14.0);
    let bar_height = crate::tab_bar::height(&metrics);
    let area = Rectangle::new(
        Point::new(0.0, bar_height),
        Size::new(WIDTH, HEIGHT - bar_height),
    );
    let label = (crate::tab_bar::box_height(&metrics) * 1.2).round();
    let mut overview = Overview::default();
    overview.row.lay_out(area, 3, case.at, label);
    overview.hover = case.hover;
    let ids = [1, 2, 3];
    let look = Look {
        metrics,
        palette: palette(),
        area,
        ids: &ids,
        front: case.front,
        open: case.open,
    };
    let (live, bar) = (live(), bar(metrics, case.front));
    let pixels = crate::text::with(|text| {
        overview.draw(&look, &live, &bar, text);
        let mut pixels = Vec::new();
        crate::raster::paint(&overview.scene, text.atlas(), &mut pixels);
        pixels
    });
    Drawn {
        pixels,
        size: (overview.scene.width, overview.scene.height),
        new: overview.row.new,
    }
}

fn golden(case: &Case) {
    let drawn = draw(case);
    check_pixels(case.name, drawn.size, &drawn.pixels);
}

/// The pixels of `after` that differ from `before`: where each is, and
/// its colour in `after`.
fn changes(before: &Drawn, after: &Drawn) -> Vec<(Point, [u8; 4])> {
    let width = before.size.0 as usize;
    before
        .pixels
        .chunks(4)
        .zip(after.pixels.chunks(4))
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(index, (_, b))| {
            let at = Point::new((index % width) as f32 + 0.5, (index / width) as f32 + 0.5);
            (at, [b[0], b[1], b[2], b[3]])
        })
        .collect()
}

fn colors(changed: &[(Point, [u8; 4])]) -> BTreeSet<[u8; 4]> {
    changed.iter().map(|(_, color)| *color).collect()
}

#[test]
fn the_overview_row_looks_as_ever() {
    let cases = [
        REST,
        HOVER_NEW,
        HOVER_DESKTOP,
        Case {
            name: "overview-glide",
            front: 1,
            open: 1.0,
            at: 0.5,
            hover: None,
        },
        Case {
            name: "overview-zoom",
            front: 1,
            open: 0.5,
            at: 1.0,
            hover: None,
        },
    ];
    for case in &cases {
        golden(case);
    }
}

#[test]
fn the_plus_card_is_hovered_as_a_desktop_is() {
    let rest = draw(&REST);
    let on_new = changes(&rest, &draw(&HOVER_NEW));
    let on_desktop = changes(&rest, &draw(&HOVER_DESKTOP));
    assert!(!on_new.is_empty(), "hovering `+` shows");
    let inside: Vec<_> = on_new
        .iter()
        .filter(|(at, _)| rest.new.contains(*at))
        .collect();
    assert!(
        inside.is_empty(),
        "the `+` card itself stays as it is, but {} pixels in it change, the first {:?}",
        inside.len(),
        inside.first()
    );
    assert_eq!(
        colors(&on_new),
        colors(&on_desktop),
        "`+` gets the ring a desktop does"
    );
}
