//! The numbered tabs' accent border: under the tab in front alone, as
//! thick as the one under the panel bars' shown channel tab.

// Quads sit on whole pixels, well inside an `f32`'s exact range.
#![allow(clippy::cast_precision_loss)]

use super::*;
use crate::chrome::Chrome;
use crate::geom::rgba;
use crate::scene::{Fill, Layers, Quad};
use crate::shapes::icon::line_width;
use crate::text::TextSystem;
use aura_ui_terminal::animation::AccentSpan;
use aura_ui_terminal::{ChatTab, Pane, PaneChrome, PaneTab, TabStyle, Theme};
use ratatui::layout::Rect;
use ratatui::style::Color as TermColor;

/// Three numbered tabs at `font_size`, `front` in front, 1 and 2 at work
/// as in the user's screenshot.
fn model(front: usize, font_size: f32) -> Model {
    Model {
        items: (1..=3)
            .map(|number| Item {
                label: number.to_string(),
                busy: number <= 2,
            })
            .collect(),
        front,
        title: "AURA-HARNESS".to_string(),
        x: 9.0,
        width: 1300.0,
        metrics: Metrics::new(font_size),
        palette: Palette::from_theme(&Theme::by_name("cyber")),
        overview: false,
    }
}

/// The bar's quads under its labels, with the pointer over `hover`.
fn drawn(model: &Model, hover: Option<Hit>) -> (Bar, Vec<Quad>) {
    let mut bar = Bar::default();
    bar.update(model.clone(), None);
    let at = hover.and_then(|hit| bar.spot(hit));
    bar.update(model.clone(), at);
    let (mut text, mut out) = (TextSystem::new(), Layers::default());
    bar.quads(&mut text, &mut out);
    (bar, out.under)
}

/// The square accent strokes that run along the whole bottom edge of a
/// tab, as `(tab, thickness)`.
fn borders(bar: &Bar, quads: &[Quad], accent: [u8; 4]) -> Vec<(usize, f32)> {
    let mut found = Vec::new();
    for (index, rect) in bar.layout.tabs.iter().enumerate() {
        for quad in quads {
            let is_border = quad.fill == Fill::Solid
                && quad.color == accent
                && quad.radius == 0
                && (quad.x as f32 - rect.x).abs() < 0.5
                && (quad.w as f32 - rect.width).abs() < 0.5
                && (quad.y as f32 + quad.h as f32 - (rect.y + rect.height)).abs() < 0.5;
            if is_border {
                found.push((index, quad.h as f32));
            }
        }
    }
    found
}

#[test]
fn only_the_tab_in_front_has_the_accent_border() {
    for front in 0..3 {
        // The pointer over a tab behind, busy or not, adds no border.
        for hover in [None, Some(Hit::Tab((front + 1) % 3))] {
            let model = model(front, 14.0);
            let (bar, quads) = drawn(&model, hover);
            let accent = rgba(model.palette.accent);
            let line = line_width(&model.metrics);
            assert_eq!(
                borders(&bar, &quads, accent),
                vec![(front, line)],
                "front {front}, pointer over {hover:?}"
            );
        }
    }
}

#[test]
fn a_working_tab_shows_a_dot_in_its_corner_not_an_underline() {
    let model = model(2, 14.0);
    let (bar, quads) = drawn(&model, None);
    let accent = rgba(model.palette.accent);
    for index in [0, 1] {
        let rect = bar.layout.tabs[index];
        let dot = quads
            .iter()
            .find(|q| {
                q.color == accent
                    && q.radius > 0
                    && q.x as f32 >= rect.center_x()
                    && (q.x as f32 + q.w as f32) <= rect.x + rect.width
                    && q.y as f32 >= rect.y
                    && (q.y as f32 + q.h as f32) <= rect.center_y()
            })
            .unwrap_or_else(|| panic!("a dot in tab {index}'s top right: {quads:?}"));
        assert_eq!(dot.w, dot.h, "round: {dot:?}");
    }
    assert_eq!(borders(&bar, &quads, accent), vec![(2, 1.0)]);
    let idle = model_idle();
    let (bar, quads) = drawn(&idle, None);
    let dots = quads.iter().filter(|q| q.color == accent && q.radius > 0);
    assert_eq!(dots.count(), 0, "no agent works: no dot");
    assert_eq!(borders(&bar, &quads, accent).len(), 1);
}

/// [`model`] with no agent at work.
fn model_idle() -> Model {
    let mut model = model(0, 14.0);
    for item in &mut model.items {
        item.busy = false;
    }
    model
}

/// The chat bar with its tabs drawn in the bottom style at `font_size`,
/// the first shown and the accent resting on it.
fn channel_tabs(font_size: f32) -> (Chrome, Palette) {
    let tabs = vec![
        PaneTab::Chat(ChatTab::Chat),
        PaneTab::Chat(ChatTab::Terminal),
    ];
    let pane = PaneChrome {
        pane: Pane::Chat,
        area: Rect::new(0, 0, 80, 30),
        bar: Rect::new(0, 0, 80, 2),
        active: Some(tabs[0]),
        tabs,
        icon_tab: None,
        lead_icon_tabs: Vec::new(),
        accent: Some(AccentSpan::on(0)),
        title: None,
        info: None,
        info_short: None,
        info_color: TermColor::Reset,
        closable: false,
        expand: None,
        scope: None,
        title_style: aura_ui_terminal::TitleStyle::Boxed,
        plan: false,
        end: aura_ui_terminal::BarEnd::Shown,
    };
    let theme = Theme::by_name("cyber").with_tab_style(TabStyle::Bottom);
    let palette = Palette::from_theme(&theme);
    let mut chrome = Chrome::default();
    let model = crate::chrome::Model {
        panes: vec![pane],
        covered: false,
        origin: Point::new(6.0, 6.0),
        metrics: Metrics::new(font_size),
        palette,
    };
    chrome.update(model, None);
    (chrome, palette)
}

/// The thickness of the accent stroke under the shown channel tab.
fn channel_border(font_size: f32) -> f32 {
    let (chrome, palette) = channel_tabs(font_size);
    let middle = chrome
        .spot(PaneTab::Chat(ChatTab::Chat))
        .expect("the chat tab is drawn");
    let (mut text, mut out) = (TextSystem::new(), Layers::default());
    chrome.quads(&mut text, &mut out, 0.0);
    let accent = rgba(palette.accent);
    let strokes: Vec<&Quad> = out
        .under
        .iter()
        .filter(|q| {
            q.fill == Fill::Solid
                && q.color == accent
                && q.y as f32 > middle.y
                && (q.x as f32) <= middle.x
                && (q.x as f32 + q.w as f32) >= middle.x
        })
        .collect();
    assert_eq!(strokes.len(), 1, "one border under the tab: {strokes:?}");
    strokes[0].h as f32
}

#[test]
fn the_numbered_tabs_border_is_as_thick_as_the_channel_tabs() {
    for font_size in [14.0, 21.0, 28.0, 42.0] {
        let model = model(1, font_size);
        let (bar, quads) = drawn(&model, None);
        let ours = borders(&bar, &quads, rgba(model.palette.accent));
        assert_eq!(ours.len(), 1, "at {font_size} px: {ours:?}");
        let channel = channel_border(font_size);
        assert!(
            (ours[0].1 - channel).abs() < f32::EPSILON,
            "at {font_size} px: numbered {} px, channel {channel} px",
            ours[0].1
        );
        assert!((channel - line_width(&model.metrics)).abs() < f32::EPSILON);
    }
}
