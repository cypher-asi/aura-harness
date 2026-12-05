//! The title bar's look, pinned in pixel goldens (`crate::golden`): idle,
//! the pointer over each box, tabs at work, the overview open, a crowded
//! bar and a cut title, each at two font sizes.

use super::*;
use crate::geom::rgba;
use crate::golden::{check_layers, Page};
use crate::scene::Layers;
use aura_ui_terminal::Theme;

fn model(tabs: usize, title: &str, width: f32, font_size: f32) -> Model {
    Model {
        items: (1..=tabs)
            .map(|number| Item {
                label: number.to_string(),
                busy: false,
            })
            .collect(),
        front: 0,
        title: title.to_string(),
        x: 9.0,
        width,
        metrics: Metrics::new(font_size),
        palette: Palette::from_theme(&Theme::by_name("cyber")),
        overview: false,
    }
}

/// The bar of `model` with the pointer over `hover`, checked against
/// golden `name`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn golden(name: &str, model: &Model, hover: Option<Hit>) {
    let mut bar = Bar::default();
    bar.update(model.clone(), None);
    let at = hover.and_then(|hit| bar.spot(hit));
    bar.update(model.clone(), at);
    assert_eq!(bar.hover(), hover, "{name}");
    let page = Page {
        width: (model.x * 2.0 + model.width) as u32,
        height: height(&model.metrics).ceil() as u32,
        background: rgba(model.palette.bg),
    };
    crate::text::with(|text| {
        let mut out = Layers::default();
        bar.quads(text, &mut out);
        check_layers(name, page, &out, None, text);
    });
}

const SIZES: [(f32, &str); 2] = [(14.0, "14"), (21.0, "21")];

#[test]
fn the_idle_bar_and_the_pointer_over_each_box_look_as_ever() {
    let hovers = [
        (None, "idle"),
        (Some(Hit::Tab(1)), "tab"),
        (Some(Hit::Overview), "overview"),
        (Some(Hit::New), "new"),
        (Some(Hit::SideToggle), "side"),
        (Some(Hit::Minimize), "minimize"),
        (Some(Hit::Maximize), "maximize"),
        (Some(Hit::Power), "power"),
    ];
    for (size, size_name) in SIZES {
        for (hover, hover_name) in hovers {
            let model = model(3, "AURA-HARNESS / AGENT01", 1300.0, size);
            golden(&format!("bar-{hover_name}-{size_name}"), &model, hover);
        }
    }
}

#[test]
fn working_tabs_the_open_overview_crowding_and_a_cut_title_look_as_ever() {
    for (size, size_name) in SIZES {
        let mut busy = model(3, "AURA-HARNESS / AGENT01", 1300.0, size);
        busy.front = 1;
        busy.items[0].busy = true;
        busy.items[1].busy = true;
        golden(&format!("bar-busy-{size_name}"), &busy, None);

        let mut open = model(3, "AURA-HARNESS / AGENT01", 1300.0, size);
        open.overview = true;
        golden(&format!("bar-overview-open-{size_name}"), &open, None);

        let crowded = model(20, "AURA-HARNESS", 300.0, size);
        golden(&format!("bar-crowded-{size_name}"), &crowded, None);

        let cut = model(2, "A RATHER LONG PROJECT NAME / AGENT", 480.0, size);
        golden(&format!("bar-cut-title-{size_name}"), &cut, None);
    }
}
