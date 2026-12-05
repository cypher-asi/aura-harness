//! Images in a sent message: a box of the image's own shape with nothing
//! behind it, a thin border hugging the pixels drawn, the pointer's spot
//! on those pixels, and the hover over them.

use super::{BORDER, HOVER_ALPHA};
use crate::chat::hits::SpotKind;
use crate::chat::{ChatCanvas, ChatColors, ChatPainter, GridCells};
use crate::geom::Point;
use crate::grid::{Metrics, Palette};
use crate::scene::{Fill, Layers, Quad};
use crate::text::TextSystem;
use aura_core_types::attachments::AttachmentKind;
use aura_ui::events::{AttachmentView, UploadState};
use aura_ui_terminal::{App, Message, MessageRole, Theme};
use std::sync::Arc;

fn png(width: u32, height: u32) -> Arc<[u8]> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([30, 60, 200, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    Arc::from(bytes.into_inner())
}

/// A hosted chat with one message carrying a `width` × `height` image.
fn chat_with_image(width: u32, height: u32) -> App {
    let mut app = App::new();
    let image = AttachmentView {
        upload_id: None,
        kind: AttachmentKind::Image,
        name: "shot.png".to_string(),
        media_type: "image/png".to_string(),
        bytes: 4096,
        label: 1,
        workspace_path: String::new(),
        local_path: None,
        preview: Some(png(width, height)),
        state: UploadState::Stored,
    };
    app.add_message(Message::new(MessageRole::User, "see [image 1]").with_attachments(vec![image]));
    crate::chat::tests::hosted(&mut app);
    app
}

fn colors() -> ChatColors {
    let theme = Theme::by_name("cyber");
    ChatColors::of(&theme, Palette::from_theme(&theme))
}

/// One frame of `app`'s chat, the pointer on attachment `hovered`.
fn frame(
    app: &App,
    painter: &mut ChatPainter,
    text: &mut TextSystem,
    hovered: Option<(u64, usize)>,
) -> Layers {
    let theme = Theme::by_name("cyber");
    let palette = Palette::from_theme(&theme);
    let canvas = ChatCanvas {
        view: app.chat_view(),
        clip: app.chat_clip(),
        grid: GridCells::default(),
        colors: colors(),
        slide: 0.0,
        selection: None,
        hovered_link: None,
        hovered_plan: None,
        hovered_image: hovered,
        input: None,
        now: std::time::Instant::now(),
        edge: None,
    };
    let mut out = Layers::default();
    let metrics = Metrics::new(14.0);
    painter.paint(
        &canvas,
        (text, metrics, palette),
        Point::new(0.0, 0.0),
        &mut out,
    );
    out
}

/// What a painted image is: its frame, its quad and its spot, in the
/// window, as left, top, right and bottom.
struct Shown {
    out: Layers,
    image: Quad,
    spot: [i32; 4],
}

/// `app`'s chat once its thumbnail is decoded, the pointer on
/// attachment `hovered`.
fn shown(app: &App, hovered: Option<usize>) -> Shown {
    let (mut painter, mut text) = (ChatPainter::default(), TextSystem::new());
    frame(app, &mut painter, &mut text, None);
    painter.wait_for_thumbnails();
    let block = app.chat_view().unwrap().doc.blocks[0].id;
    let out = frame(app, &mut painter, &mut text, hovered.map(|at| (block, at)));
    let images: Vec<Quad> = (out.over.iter())
        .filter(|quad| quad.fill == Fill::Image)
        .copied()
        .collect();
    assert_eq!(images.len(), 1, "one image drawn: {images:?}");
    let top = painter.top_of(block).unwrap().round();
    let spots = painter.painted_spots();
    let spot = (spots.iter().flat_map(|(_, spots)| spots.iter()))
        .find(|spot| matches!(spot.kind, SpotKind::Attachment { index: 0 }))
        .expect("the image's spot");
    #[allow(clippy::cast_possible_truncation)]
    let spot = {
        let [x0, y0, x1, y1] = spot.rect;
        [x0 as i32, (top + y0) as i32, x1 as i32, (top + y1) as i32]
    };
    Shown {
        out,
        image: images[0],
        spot,
    }
}

fn rect_of(quad: &Quad) -> [i32; 4] {
    [quad.x, quad.y, quad.right(), quad.bottom()]
}

/// The solid quads of `layer` in `color`.
fn solid_in(layer: &[Quad], color: [u8; 4]) -> Vec<[i32; 4]> {
    (layer.iter())
        .filter(|quad| quad.fill == Fill::Solid && quad.color == color)
        .map(rect_of)
        .collect()
}

/// The four sides of a frame `BORDER` wide just outside `rect`.
#[allow(clippy::cast_possible_truncation)]
fn frame_round([x0, y0, x1, y1]: [i32; 4]) -> Vec<[i32; 4]> {
    let b = BORDER as i32;
    vec![
        [x0 - b, y0 - b, x1 + b, y0],
        [x0 - b, y1, x1 + b, y1 + b],
        [x0 - b, y0, x0, y1],
        [x1, y0, x1 + b, y1],
    ]
}

#[test]
fn a_thumbnail_takes_its_images_shape_never_enlarged() {
    let cases = [
        ((400, 100), "wide"),
        ((100, 400), "tall"),
        ((20, 10), "small"),
    ];
    for ((width, height), what) in cases {
        let shown = shown(&chat_with_image(width, height), None);
        let (w, h) = (f64::from(shown.image.w), f64::from(shown.image.h));
        let aspect = f64::from(width) / f64::from(height);
        assert!(
            (w / h - aspect).abs() < 0.05 * aspect,
            "{what}: {w}×{h}, no letterbox"
        );
        assert!(
            shown.image.w <= width && shown.image.h <= height,
            "{what}: never enlarged"
        );
        assert_eq!(
            shown.spot,
            rect_of(&shown.image),
            "{what}: the spot is the image"
        );
    }
    let small = shown(&chat_with_image(20, 10), None);
    assert_eq!((small.image.w, small.image.h), (20, 10), "shown 1:1");
}

#[test]
fn the_border_hugs_the_image_and_nothing_fills_behind_it() {
    let shown = shown(&chat_with_image(400, 100), None);
    let image = rect_of(&shown.image);
    let mut border = solid_in(&shown.out.under, colors().faint);
    border.retain(|rect| frame_round(image).contains(rect));
    assert_eq!(border.len(), 4, "a side each way: {border:?}");
    let [x0, y0, x1, y1] = image;
    let near = |quad: &&Quad| {
        quad.x >= x0 - 2 && quad.y >= y0 - 2 && quad.right() <= x1 + 2 && quad.bottom() <= y1 + 2
    };
    let around: Vec<[i32; 4]> = (shown.out.under.iter().chain(&shown.out.over))
        .filter(|quad| quad.fill == Fill::Solid)
        .filter(near)
        .map(rect_of)
        .collect();
    assert_eq!(around.len(), 4, "only the border, no fill: {around:?}");
    let card = colors().card;
    let behind =
        (shown.out.under.iter()).filter(|quad| quad.color == card && quad.fill == Fill::Solid);
    let overlaps =
        |quad: &&Quad| quad.x < x1 && quad.right() > x0 && quad.y < y1 && quad.bottom() > y0;
    assert_eq!(behind.filter(overlaps).count(), 0, "no gray box behind it");
}

#[test]
fn the_hover_lights_the_border_and_veils_the_image() {
    let resting = shown(&chat_with_image(400, 100), None);
    let lit = shown(&chat_with_image(400, 100), Some(0));
    let image = rect_of(&lit.image);
    let colors = colors();
    let mut border = solid_in(&lit.out.under, colors.muted);
    border.retain(|rect| frame_round(image).contains(rect));
    assert_eq!(border.len(), 4, "the border lit");
    let [r, g, b, _] = colors.text;
    let veil = solid_in(&lit.out.over, [r, g, b, HOVER_ALPHA]);
    assert_eq!(veil, vec![image], "a veil on the image");
    let over = &lit.out.over;
    let drawn = over.iter().position(|quad| quad.fill == Fill::Image);
    let veiled = (over.iter()).position(|quad| quad.fill == Fill::Solid && rect_of(quad) == image);
    assert!(drawn < veiled, "over the image");
    assert!(
        solid_in(&resting.out.over, [r, g, b, HOVER_ALPHA]).is_empty(),
        "no veil at rest"
    );
}
