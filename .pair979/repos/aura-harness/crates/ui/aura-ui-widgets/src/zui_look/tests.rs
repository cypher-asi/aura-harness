use super::*;
use crate::themes::Theme as AuraTheme;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect as Area;
use std::time::Instant;
use zui::geom::{Point, Rect};
use zui::kit::{Button, ButtonProps};
use zui::layout::MonoMeasure;
use zui::style::token::*;
use zui::{render, Component, Cx, Event, ViewCx};

#[test]
fn the_zui_theme_takes_the_aura_themes_colours_and_the_fold() {
    let aura = AuraTheme::default();
    let zui = theme(&aura);
    assert!(zui.check().is_empty(), "{:?}", zui.check());
    assert_eq!(
        zui.token::<Color>(COLOR_ACCENT),
        rgb(aura.colors.success),
        "the accent is the theme's"
    );
    assert_eq!(
        zui.token::<std::time::Duration>(zui::style::token::DURATION_FOLD),
        Some(aura_ui::design::FOLD)
    );
}

#[test]
fn the_default_theme_is_the_aura_theme_of_the_style_guide() {
    let zui = theme(&AuraTheme::default());
    let aura = zui::kit::aura::theme();
    for (token, color) in zui::kit::aura::Palette::CYBER.roles() {
        assert_eq!(zui.token::<Color>(token), Some(color), "{}", token.name());
        assert_eq!(aura.token::<Color>(token), Some(color), "{}", token.name());
    }
    assert_eq!(
        zui.tokens, aura.tokens,
        "nothing but the colours is the terminal's"
    );
}

#[test]
fn named_and_indexed_colours_map_to_xterms_palette() {
    assert_eq!(rgb(TermColor::Reset), None);
    assert_eq!(rgb(TermColor::Rgb(1, 2, 3)), Some(Color::rgb(1, 2, 3)));
    assert_eq!(rgb(TermColor::White), Some(Color::rgb(255, 255, 255)));
    assert_eq!(rgb(TermColor::Indexed(16)), Some(Color::rgb(0, 0, 0)));
    assert_eq!(
        rgb(TermColor::Indexed(231)),
        Some(Color::rgb(255, 255, 255))
    );
    assert_eq!(rgb(TermColor::Indexed(232)), Some(Color::rgb(8, 8, 8)));
}

#[test]
fn a_role_paints_back_as_the_terminals_own_colour() {
    let mut aura = AuraTheme::default();
    aura.colors.muted = TermColor::Gray;
    let colors = TermColors::of(&aura);
    let gray = rgb(TermColor::Gray).unwrap_or_default();
    assert_eq!(colors.term(gray), TermColor::Gray);
    assert_eq!(colors.term(Color::rgb(1, 2, 3)), TermColor::Rgb(1, 2, 3));
}

#[test]
fn a_hovered_zui_button_paints_its_label_on_the_hover_fill() {
    let aura = AuraTheme::default();
    let zui = theme(&aura);
    let now = Instant::now();
    let props = ButtonProps::label("ok", "OK");
    let mut state = zui::behavior::Interaction::default();
    let bounds = Rect::new(0.0, 0.0, 4.0, 1.0);
    Button::update(
        &props,
        &mut state,
        &Event::PointerMove(Point::new(1.0, 0.5)),
        &Cx::new(now, bounds, &zui),
    );
    let view = Button::view(&props, &state, &ViewCx::new(now, &zui));
    let frame = render(
        &view,
        &zui,
        Rect::new(0.0, 0.0, 10.0, 1.0),
        &MonoMeasure::CELLS,
    );
    let mut buf = Buffer::empty(Area::new(2, 1, 10, 1));
    cells::paint(&frame.list, &mut buf, &TermColors::of(&aura));
    let row: String = (2..12).map(|x| buf[(x, 1)].symbol().to_string()).collect();
    assert_eq!(row.trim_end(), " OK", "padded by one cell");
    assert_eq!(buf[(2, 1)].bg, aura.colors.surface_hover);
    assert_eq!(
        buf[(3, 1)].fg,
        aura.colors.text,
        "the kit brightens to the text"
    );
}

#[test]
fn centred_and_end_aligned_text_sits_across_its_cells() {
    use zui::paint::{DisplayList, Item};
    use zui::style::{TextAlign, TextStyle};
    let aura = AuraTheme::default();
    let text = |align| Item::Text {
        rect: Rect::new(0.0, 0.0, 8.0, 1.0),
        text: "ab".to_string(),
        style: TextStyle::default(),
        align,
        color: zui::Color::rgb(200, 200, 200),
    };
    for (align, want) in [
        (TextAlign::Start, "ab      "),
        (TextAlign::Center, "   ab   "),
        (TextAlign::End, "      ab"),
    ] {
        let list = DisplayList {
            items: vec![text(align)],
        };
        let mut buf = Buffer::empty(Area::new(0, 0, 8, 1));
        cells::paint(&list, &mut buf, &TermColors::of(&aura));
        let row: String = (0..8).map(|x| buf[(x, 0)].symbol().to_string()).collect();
        assert_eq!(row, want, "{align:?}");
    }
}
