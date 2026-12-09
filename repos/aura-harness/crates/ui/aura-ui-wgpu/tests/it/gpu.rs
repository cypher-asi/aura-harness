//! Frames drawn on the GPU and read back. Without an adapter each test
//! says why and passes: the scene tests cover the CPU side anyway.

use aura_ui_wgpu::{png, Fonts, Offscreen};
use zui::paint::Item;
use zui::style::{Family, TextAlign, TextStyle};
use zui::{Color, DisplayList, Rect};

const BLACK: Color = Color {
    r: 0,
    g: 0,
    b: 0,
    a: 255,
};
const RED: Color = Color {
    r: 255,
    g: 0,
    b: 0,
    a: 255,
};
const WHITE: Color = Color {
    r: 255,
    g: 255,
    b: 255,
    a: 255,
};

fn offscreen() -> Option<Offscreen> {
    match Offscreen::new() {
        Ok(gpu) => {
            println!("drawing on {}", gpu.adapter_name());
            Some(gpu)
        }
        Err(error) => {
            println!("no GPU here, skipped: {error}");
            None
        }
    }
}

fn rect(at: Rect, radius: f32) -> Item {
    Item::Rect {
        rect: at,
        fill: Some(RED),
        border: None,
        radius,
        shadow: None,
    }
}

/// `items` drawn on 100 by 60 pixels (times `scale`) over black.
fn draw(gpu: &mut Offscreen, items: Vec<Item>, scale: f32) -> (Vec<u8>, u32) {
    let fonts = Fonts::new();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (w, h) = ((100.0 * scale) as u32, (60.0 * scale) as u32);
    let list = DisplayList { items };
    (gpu.read(&fonts, &list, (w, h), scale, BLACK).unwrap(), w)
}

fn pixel(pixels: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * width + x) * 4) as usize;
    [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
}

fn lit(pixels: &[u8], width: u32, area: Rect) -> usize {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (x0, y0, x1, y1) = (
        area.x as u32,
        area.y as u32,
        area.right() as u32,
        area.bottom() as u32,
    );
    (y0..y1)
        .flat_map(|y| (x0..x1).map(move |x| (x, y)))
        .filter(|&(x, y)| pixel(pixels, width, x, y)[..3] != [0, 0, 0])
        .count()
}

#[test]
fn a_box_is_red_inside_and_black_outside_with_round_corners() {
    let Some(mut gpu) = offscreen() else { return };
    let (pixels, w) = draw(
        &mut gpu,
        vec![rect(Rect::new(10.0, 10.0, 40.0, 30.0), 8.0)],
        1.0,
    );
    assert_eq!(pixel(&pixels, w, 30, 25), [255, 0, 0, 255]);
    assert_eq!(pixel(&pixels, w, 70, 25), [0, 0, 0, 255]);
    assert_eq!(
        pixel(&pixels, w, 10, 10)[..3],
        [0, 0, 0],
        "the corner is rounded off"
    );
}

#[test]
fn a_clip_cuts_what_is_under_it() {
    let Some(mut gpu) = offscreen() else { return };
    let items = vec![
        Item::PushClip(Rect::new(0.0, 0.0, 30.0, 60.0)),
        rect(Rect::new(10.0, 10.0, 60.0, 30.0), 0.0),
        Item::PopClip,
    ];
    let (pixels, w) = draw(&mut gpu, items, 1.0);
    assert_eq!(pixel(&pixels, w, 20, 20), [255, 0, 0, 255]);
    assert_eq!(pixel(&pixels, w, 50, 20), [0, 0, 0, 255]);
}

#[test]
fn text_lights_its_rect_and_nothing_far_from_it() {
    let Some(mut gpu) = offscreen() else { return };
    let style = TextStyle {
        size: 16.0,
        line: 1.25,
        family: Family::Sans,
        ..TextStyle::default()
    };
    let text = Item::Text {
        rect: Rect::new(5.0, 5.0, 90.0, 20.0),
        text: "Hello".to_string(),
        style,
        align: TextAlign::Start,
        color: WHITE,
    };
    let (pixels, w) = draw(&mut gpu, vec![text], 1.0);
    assert!(lit(&pixels, w, Rect::new(5.0, 5.0, 90.0, 20.0)) > 30);
    assert_eq!(lit(&pixels, w, Rect::new(0.0, 35.0, 100.0, 25.0)), 0);
}

#[test]
fn twice_the_scale_paints_four_times_the_pixels() {
    let Some(mut gpu) = offscreen() else { return };
    let item = || rect(Rect::new(10.0, 10.0, 20.0, 10.0), 0.0);
    let (one, w1) = draw(&mut gpu, vec![item()], 1.0);
    let (two, w2) = draw(&mut gpu, vec![item()], 2.0);
    let all = |w: u32, scale: f32| {
        Rect::new(0.0, 0.0, f32::from(u16::try_from(w).unwrap()), 60.0 * scale)
    };
    assert_eq!(lit(&one, w1, all(w1, 1.0)), 200);
    assert_eq!(lit(&two, w2, all(w2, 2.0)), 800);
    assert!(png(w2, 120, &two).starts_with(b"\x89PNG"));
}
