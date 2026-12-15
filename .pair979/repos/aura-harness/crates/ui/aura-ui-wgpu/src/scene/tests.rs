use super::*;
use zui::paint::Layer;
use zui::style::{TextAlign, TextStyle};
use zui::{Point, Size};

const WHITE: Color = Color {
    r: 255,
    g: 255,
    b: 255,
    a: 255,
};

fn scene(items: Vec<Item>, scale: f32) -> Scene {
    let fonts = Fonts::new();
    let mut atlas = Atlas::default();
    build(
        &DisplayList { items },
        &fonts,
        &mut atlas,
        (400, 300),
        scale,
    )
}

fn filled(rect: Rect) -> Item {
    Item::Rect {
        rect,
        fill: Some(WHITE),
        border: None,
        radius: 4.0,
        shadow: None,
    }
}

fn body() -> TextStyle {
    TextStyle {
        size: 16.0,
        line: 1.25,
        family: zui::style::Family::Sans,
        ..TextStyle::default()
    }
}

#[test]
fn a_rect_is_one_box_in_pixels() {
    let built = scene(vec![filled(Rect::new(10.0, 20.0, 30.0, 40.0))], 2.0);
    assert_eq!(built.instances.len(), 1);
    let only = built.instances[0];
    assert_eq!(only.rect, [20.0, 40.0, 60.0, 80.0]);
    assert_eq!((only.radius, only.kind), (8.0, Kind::Box));
    assert_eq!(built.batches[0].scissor, [0, 0, 400, 300]);
}

#[test]
fn clips_nest_and_pop() {
    let built = scene(
        vec![
            Item::PushClip(Rect::new(0.0, 0.0, 100.0, 100.0)),
            Item::PushClip(Rect::new(50.0, 50.0, 100.0, 100.0)),
            filled(Rect::new(0.0, 0.0, 10.0, 10.0)),
            Item::PopClip,
            filled(Rect::new(0.0, 0.0, 10.0, 10.0)),
            Item::PopClip,
            filled(Rect::new(0.0, 0.0, 10.0, 10.0)),
        ],
        1.0,
    );
    let scissors: Vec<[u32; 4]> = built.batches.iter().map(|b| b.scissor).collect();
    assert_eq!(
        scissors,
        vec![[50, 50, 50, 50], [0, 0, 100, 100], [0, 0, 400, 300]]
    );
}

#[test]
fn a_layer_fades_and_moves_what_is_under_it() {
    let layer = Layer {
        opacity: 0.5,
        offset: Point::new(10.0, 0.0),
        scale: 1.0,
        origin: Point::default(),
    };
    let built = scene(
        vec![
            Item::PushLayer(layer),
            filled(Rect::new(0.0, 0.0, 10.0, 10.0)),
            Item::PopLayer,
            filled(Rect::new(0.0, 0.0, 10.0, 10.0)),
        ],
        1.0,
    );
    assert_eq!(built.instances[0].rect[0], 10.0);
    assert_eq!(built.instances[0].color[3], 128);
    assert_eq!(built.instances[1].rect[0], 0.0);
    assert_eq!(built.instances[1].color[3], 255);
}

#[test]
fn text_is_glyphs_inside_its_rect_and_spaces_draw_nothing() {
    let rect = Rect::new(10.0, 10.0, 200.0, 30.0);
    let text = |text: &str| Item::Text {
        rect,
        text: text.to_string(),
        style: body(),
        align: TextAlign::Start,
        color: WHITE,
    };
    let built = scene(vec![text("Hi you")], 1.0);
    assert_eq!(built.instances.len(), 5, "five letters, no space");
    for glyph in &built.instances {
        assert_eq!(glyph.kind, Kind::Glyph);
        let [x, y, w, h] = glyph.rect;
        assert!(
            x >= 10.0 && x + w <= 210.0 && y >= 10.0 && y + h <= 40.0,
            "{glyph:?}"
        );
    }
    assert!(scene(vec![text("   ")], 1.0).instances.is_empty());
}

#[test]
fn text_measures_wider_when_longer_or_bigger() {
    use zui::layout::TextMeasure;
    let fonts = Fonts::new();
    let style = body();
    let big = TextStyle {
        size: 32.0,
        ..style
    };
    let short = fonts.text("Hello", &style);
    let long = fonts.text("Hello there", &style);
    assert!(long.w > short.w && short.w > 0.0);
    assert!(fonts.text("Hello", &big).w > short.w * 1.8);
    assert_eq!(short.h, 20.0);
    assert_eq!(fonts.icon(&style), Size::new(20.0, 20.0));
}
