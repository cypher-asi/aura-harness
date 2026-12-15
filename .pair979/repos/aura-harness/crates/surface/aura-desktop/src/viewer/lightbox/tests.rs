//! The lightbox: where the image goes in the window, how far open it is
//! at a fixed clock, and what a frame of it paints.

use super::*;
use crate::geom::{Point, Rectangle, Size};
use crate::grid::{Metrics, Palette};
use crate::scene::{Fill, Layers};
use crate::text::TextSystem;
use aura_ui::design::FOLD;
use aura_ui_terminal::view::chat::{GalleryImage, ImageSource};
use ratatui::layout::Rect;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn png(width: u32, height: u32) -> Arc<[u8]> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([30, 60, 200, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    Arc::from(bytes.into_inner())
}

fn hosted(width: u32, height: u32, position: (usize, usize)) -> HostedImage {
    HostedImage {
        body: Rect::new(0, 0, 100, 40),
        image: GalleryImage {
            id: u64::from(width) << 32 | u64::from(height),
            name: "shot.png".to_string(),
            media_type: "image/png".to_string(),
            bytes: 2048,
            source: ImageSource {
                path: None,
                bytes: Some(png(width, height)),
            },
        },
        position,
    }
}

fn area(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
    Rectangle::new(Point::new(x, y), Size::new(width, height))
}

fn rect(r: Rectangle) -> (f32, f32, f32, f32) {
    (r.x, r.y, r.width, r.height)
}

#[test]
fn an_image_fits_the_window_keeping_its_shape_centered_and_never_enlarged() {
    let room = area(20.0, 30.0, 800.0, 600.0);
    let cases = [
        (
            (4000, 1000),
            (20.0, 230.0, 800.0, 200.0),
            "wide: as wide as the room",
        ),
        (
            (1000, 4000),
            (345.0, 30.0, 150.0, 600.0),
            "tall: as tall as the room",
        ),
        (
            (200, 100),
            (320.0, 280.0, 200.0, 100.0),
            "small: its own pixels",
        ),
        ((800, 600), (20.0, 30.0, 800.0, 600.0), "just fits"),
    ];
    for (pixels, want, what) in cases {
        assert_eq!(rect(fit(pixels, room)), want, "{what}");
    }
}

#[test]
fn the_room_leaves_a_margin_and_the_captions_line() {
    let metrics = Metrics::new(14.0);
    let window = Size::new(1200.0, 800.0);
    let room = room(window, metrics);
    let margin = (metrics.cell.height * 2.0).round();
    assert_eq!((room.x, room.y), (margin, margin));
    assert_eq!(room.width, window.width - 2.0 * margin);
    assert!(
        room.y + room.height < window.height - margin,
        "a line under it"
    );
}

#[test]
fn it_opens_and_closes_over_the_fold_motion() {
    let start = Instant::now();
    let mut lightbox = Lightbox::default();
    assert!(!lightbox.is_open());
    assert!(lightbox.openness(start).abs() < f32::EPSILON);

    lightbox.show(Some(hosted(40, 20, (0, 1))), start);
    assert!(lightbox.is_open(), "opening");
    assert!(lightbox.moving(start));
    let half = lightbox.openness(start + FOLD / 2);
    assert!(half > 0.0 && half < 1.0, "part way: {half}");
    assert!((lightbox.openness(start + FOLD) - 1.0).abs() < f32::EPSILON);

    let open = start + FOLD + Duration::from_millis(10);
    lightbox.show(Some(hosted(40, 20, (0, 1))), open);
    assert!(!lightbox.moving(open), "open and still");

    lightbox.show(None, open);
    assert!(!lightbox.is_open(), "closing");
    assert!(lightbox.moving(open));
    assert!(lightbox.image().is_some(), "the image kept as it fades");
    assert!((lightbox.openness(open) - 1.0).abs() < f32::EPSILON);
    assert!(lightbox.openness(open + FOLD).abs() < f32::EPSILON);

    lightbox.show(None, open + FOLD + Duration::from_millis(10));
    assert!(lightbox.image().is_none(), "gone once faded");
    assert!(!lightbox.moving(open + FOLD * 2));
}

/// A frame of `lightbox` at `window`, painted after its picture is made.
fn painted(viewer: &mut ImageViewer, lightbox: &mut Lightbox, window: Size) -> Layers {
    let theme = aura_ui_terminal::Theme::by_name("cyber");
    let mut text = TextSystem::new();
    let mut paint = |viewer: &mut ImageViewer, lightbox: &mut Lightbox| {
        let mut out = Layers::default();
        let frame = Frame {
            text: &mut text,
            metrics: Metrics::new(14.0),
            palette: Palette::from_theme(&theme),
            window,
        };
        viewer.paint_lightbox(lightbox, frame, &mut out);
        out
    };
    paint(viewer, lightbox);
    viewer.wait_ready();
    paint(viewer, lightbox)
}

#[test]
fn a_frame_dims_the_window_and_draws_the_image_fitted_over_it() {
    let start = Instant::now();
    let window = Size::new(1200.0, 800.0);
    let (mut viewer, mut lightbox) = (ImageViewer::default(), Lightbox::default());
    lightbox.show(Some(hosted(3000, 1000, (1, 3))), start);
    lightbox.show(Some(hosted(3000, 1000, (1, 3))), start + FOLD);
    let out = painted(&mut viewer, &mut lightbox, window);

    let backdrop = out.under.first().expect("the backdrop");
    assert_eq!(
        (backdrop.x, backdrop.y, backdrop.w, backdrop.h),
        (0, 0, 1200, 800)
    );
    assert_eq!(backdrop.color, [0, 0, 0, 184], "black, 72% over the app");

    // The picture is painted with the boxes, under the caption's glyphs.
    let picture: Vec<_> = (out.under.iter().chain(&out.over))
        .filter(|quad| quad.fill == Fill::Picture)
        .collect();
    assert_eq!(picture.len(), 1);
    let quad = picture[0];
    assert_eq!(quad.color[3], 255, "fully open");
    let room = room(window, Metrics::new(14.0));
    let shown = fit((3000, 1000), room);
    #[allow(clippy::cast_precision_loss)]
    let drawn = (quad.x as f32, quad.y as f32, quad.w as f32, quad.h as f32);
    assert_eq!(drawn, rect(shown), "fitted and centered");
    assert_eq!(quad.w, 3 * quad.h, "its shape kept");
    assert_eq!(lightbox.drawn().map(rect), Some(rect(shown)));
    let middle = Point::new(shown.center_x(), shown.center_y());
    assert!(lightbox.holds(middle), "a press on it keeps it open");
    assert!(
        !lightbox.holds(Point::new(5.0, 5.0)),
        "one off it closes it"
    );
    assert!(out.over.len() > 1, "the caption's glyphs");
    assert_eq!(
        caption_text(lightbox.image().unwrap()),
        "shot.png \u{b7} 2 of 3 \u{b7} PNG \u{b7} 2 KB"
    );
}

#[test]
fn half_open_it_is_half_as_dark_and_the_image_half_faded() {
    let start = Instant::now();
    let (mut viewer, mut lightbox) = (ImageViewer::default(), Lightbox::default());
    let image = hosted(40, 20, (0, 1));
    lightbox.show(Some(image.clone()), start);
    let at = start + FOLD / 2;
    lightbox.show(Some(image), at);
    let open = lightbox.openness(at);
    let out = painted(&mut viewer, &mut lightbox, Size::new(800.0, 600.0));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let byte = |alpha: f32| (alpha * 255.0).round() as u8;
    assert_eq!(out.under[0].color[3], byte(BACKDROP_ALPHA * open));
    let picture = (out.under.iter().chain(&out.over)).find(|quad| quad.fill == Fill::Picture);
    assert_eq!(picture.map(|quad| quad.color[3]), Some(byte(open)));
}

#[test]
fn a_close_while_it_opens_turns_the_fade_round_without_a_jump() {
    let start = Instant::now();
    let mut lightbox = Lightbox::default();
    lightbox.show(Some(hosted(40, 20, (0, 1))), start);
    let midway = start + FOLD / 3;
    let open = lightbox.openness(midway);
    assert!(open > 0.0 && open < 1.0, "{open}");
    lightbox.show(None, midway);
    assert!(!lightbox.is_open());
    assert!((lightbox.openness(midway) - open).abs() < 1e-4, "no jump");
    assert!(lightbox.openness(midway + FOLD / 10) < open, "fading out");
    lightbox.show(None, midway + FOLD);
    assert!(lightbox.image().is_none(), "gone sooner than a whole fade");
}
