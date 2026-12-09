//! zui components drawn as the window's quads, at the window's sizes and
//! in its palette.

use super::painter::{apply_layer, clip};
use super::*;
use crate::geom::rgba;
use crate::scene::{fill_round, Fill};
use aura_ui::design::ICON_BUTTON_RADIUS;
use std::time::Instant;
use zui::component::{Cursor, Sizing};
use zui::kit::{Button, ButtonProps, IconButton, IconButtonProps};
use zui::layout::TextMeasure;
use zui::{render, Component, Cx, Event, Node, ViewCx};

fn palette() -> Palette {
    Palette::from_theme(&aura_ui_terminal::Theme::default())
}

#[test]
fn the_window_theme_is_complete_and_sized_like_the_windows_buttons() {
    let metrics = Metrics::new(crate::theme::DEFAULT_FONT_SIZE);
    let theme = theme(&palette(), &metrics);
    assert!(theme.check().is_empty(), "{:?}", theme.check());
    let side = theme.token::<f32>(SIZE_ICON_BUTTON).unwrap_or_default();
    assert!((side - icon_button_side(metrics.cell.height)).abs() < f32::EPSILON);
    assert_eq!(
        theme
            .token::<Color>(COLOR_SURFACE_HOVER)
            .map(Color::to_array),
        Some(rgba(palette().hover))
    );
}

#[test]
fn a_hovered_icon_button_draws_the_rounded_hover_fill_and_its_icon() {
    let metrics = Metrics::new(crate::theme::DEFAULT_FONT_SIZE);
    let theme = theme(&palette(), &metrics);
    let now = Instant::now();
    let props = IconButtonProps::new("close", "close");
    let mut state = Default::default();
    let side = icon_button_side(metrics.cell.height);
    let bounds = Rect::new(10.0, 10.0, side, side);
    let cx = Cx::new(now, bounds, &theme);
    IconButton::update(
        &props,
        &mut state,
        &Event::PointerMove(bounds.center()),
        &cx,
    );
    let view = Node::row()
        .child(Node::column().width(Sizing::Share(0.0)))
        .child(IconButton::view(&props, &state, &ViewCx::new(now, &theme)));
    let quads = crate::text::with(|text| {
        let frame = render(&view, &theme, bounds, &PixelMeasure::new(text));
        assert_eq!(
            frame.list.hit(bounds.center()).map(|(_, c)| c),
            Some(Cursor::Pointer)
        );
        let mut out = Layers::default();
        let mut canvas = Canvas {
            text,
            images: &mut NoImages,
            line: 1.0,
        };
        paint(&frame.list, &mut canvas, &mut out);
        out.under
    });
    let fill = quads.first().copied().unwrap_or_else(|| panic!("no quads"));
    assert_eq!(fill.color, rgba(palette().hover));
    assert_eq!(fill.radius, ICON_BUTTON_RADIUS);
    assert_eq!((fill.x, fill.y), (10, 10));
    assert!(
        quads.iter().any(|q| q.fill == Fill::Mask),
        "the icon is drawn"
    );
}

#[test]
fn a_button_label_is_measured_and_written_with_the_windows_fonts() {
    let metrics = Metrics::new(crate::theme::DEFAULT_FONT_SIZE);
    let theme = theme(&palette(), &metrics);
    let now = Instant::now();
    let props = ButtonProps::label("ok", "Copy");
    let view = Button::view(&props, &Default::default(), &ViewCx::new(now, &theme));
    let area = Rect::new(0.0, 0.0, 400.0, 40.0);
    let (width, quads) = crate::text::with(|text| {
        let style = theme.token::<TextStyle>(TYPE_LABEL).unwrap_or_default();
        let width = PixelMeasure::new(text).text("Copy", &style).w;
        let frame = render(&view, &theme, area, &PixelMeasure::new(text));
        let mut out = Layers::default();
        let mut canvas = Canvas {
            text,
            images: &mut NoImages,
            line: 1.0,
        };
        paint(&frame.list, &mut canvas, &mut out);
        (width, out)
    });
    assert!(width > 0.0);
    assert!(
        quads.over.len() >= 4,
        "a glyph a letter: {}",
        quads.over.len()
    );
}

#[test]
fn clips_cut_and_layers_move_and_fade() {
    let mut quads = Vec::new();
    fill_round(&mut quads, 0.0, 0.0, 20.0, 20.0, palette().accent, 0);
    clip(&mut quads, 0, Rect::new(5.0, 5.0, 10.0, 10.0));
    assert_eq!(
        (quads[0].x, quads[0].y, quads[0].w, quads[0].h),
        (5, 5, 10, 10)
    );
    let layer = zui::paint::Layer {
        opacity: 0.5,
        offset: zui::Point::new(3.0, -2.0),
        scale: 1.0,
        origin: zui::Point::default(),
    };
    let alpha = quads[0].color[3];
    apply_layer(&mut quads, 0, &layer);
    assert_eq!((quads[0].x, quads[0].y), (8, 3));
    assert_eq!(quads[0].color[3], alpha / 2 + alpha % 2);
}

#[test]
fn a_listed_box_paints_as_the_fill_it_stands_for() {
    let ink = crate::geom::Color::from_rgb8(0x12, 0x34, 0x56);
    let mut want = Vec::new();
    fill_round(&mut want, 3.0, 1.0, 20.0, 9.0, ink, 4);
    let [r, g, b, a] = rgba(ink);
    let item = zui::paint::Item::Rect {
        rect: Rect::new(3.0, 1.0, 20.0, 9.0),
        fill: Some(Color::rgba(r, g, b, a)),
        border: None,
        radius: 4.0,
        shadow: None,
    };
    let mut got = Vec::new();
    boxes(&[item, zui::paint::Item::PopClip], &mut got);
    assert_eq!(got, want);
}
