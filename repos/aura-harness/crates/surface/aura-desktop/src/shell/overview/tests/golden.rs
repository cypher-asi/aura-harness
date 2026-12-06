//! The overview's look, pinned in pixel goldens (`crate::golden`): the
//! row at rest with placeholders, the front one large, the pointer on
//! `+` and on a desktop behind, the front mid-glide, and the zoom half
//! open. Drawn from a fixed row, a made-up live desktop and the tab bar,
//! on a fixed clock.

use super::super::compose::Look;
use super::super::layout::Spot;
use super::super::Overview;
use crate::geom::{rgba, Point, Rectangle, Size};
use crate::golden::check_scene;
use crate::grid::{Metrics, Palette};
use crate::scene::{Quad, Scene};
use crate::tab_bar::{Bar, Item, Model};
use aura_ui_terminal::Theme;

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

fn golden(case: &Case) {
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
    crate::text::with(|text| {
        overview.draw(&look, &live, &bar, text);
        check_scene(case.name, &overview.scene, text);
    });
}

#[test]
fn the_overview_row_looks_as_ever() {
    let cases = [
        Case {
            name: "overview-rest",
            front: 0,
            open: 1.0,
            at: 0.0,
            hover: None,
        },
        Case {
            name: "overview-hover-new",
            front: 0,
            open: 1.0,
            at: 0.0,
            hover: Some(Spot::New),
        },
        Case {
            name: "overview-hover-desktop",
            front: 0,
            open: 1.0,
            at: 0.0,
            hover: Some(Spot::Desktop(2)),
        },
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
