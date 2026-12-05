use super::worker::{decode, fit_within, picture_of};
use super::*;
use crate::geom::{Point, Size};
use aura_ui_terminal::view::chat::{GalleryImage, ImageSource};
use ratatui::layout::Rect;

fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_fn(width, height, |x, _| {
        image::Rgba([u8::try_from(x % 256).unwrap(), 10, 10, 255])
    });
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

fn hosted(id: u64, source: ImageSource) -> HostedImage {
    HostedImage {
        body: Rect::new(2, 2, 40, 20),
        image: GalleryImage {
            id,
            name: "shot.png".to_string(),
            media_type: "image/png".to_string(),
            bytes: 1,
            source,
        },
        position: (0, 1),
    }
}

fn in_memory(bytes: Vec<u8>) -> ImageSource {
    ImageSource {
        path: None,
        bytes: Some(Arc::from(bytes)),
    }
}

#[test]
fn an_image_fits_its_box_keeping_its_shape_and_is_never_enlarged() {
    let cases = [
        ((4000, 2000), (1000, 800), (1000, 500)),
        ((2000, 4000), (1000, 800), (400, 800)),
        ((300, 200), (1000, 800), (300, 200)),
        ((1000, 800), (1000, 800), (1000, 800)),
        ((10_000, 3), (100, 100), (100, 1)),
        ((0, 0), (100, 100), (1, 1)),
    ];
    for (image, room, fitted) in cases {
        assert_eq!(fit_within(image, room), fitted, "{image:?} in {room:?}");
    }
}

#[test]
fn a_picture_is_the_fitted_size_with_its_pixels_and_a_new_id_each_time() {
    let image = decode(&png(800, 400)).unwrap();
    let small = picture_of(&image, (200, 200));
    assert_eq!((small.width, small.height), (200, 100));
    assert_eq!(small.rgba.len(), 200 * 100 * 4);
    let whole = picture_of(&image, (4000, 4000));
    assert_eq!((whole.width, whole.height), (800, 400), "never enlarged");
    assert_eq!(&whole.rgba[..4], &[0, 10, 10, 255], "its own pixels, 1:1");
    assert_ne!(small.id, whole.id);
    assert!(decode(b"not an image").is_none());
}

#[test]
fn the_viewer_reads_the_original_file_before_the_bytes_in_memory() {
    let dir = std::env::temp_dir().join(format!("aura-viewer-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let original = dir.join("big.png");
    std::fs::write(&original, png(600, 300)).unwrap();
    let source = ImageSource {
        path: Some(original),
        bytes: Some(Arc::from(png(60, 30))),
    };
    let mut viewer = ImageViewer::default();
    let image = hosted(7, source);
    assert!(
        viewer.picture(&image, (1000, 1000)).is_none(),
        "made off the thread"
    );
    assert!(viewer.waiting());
    viewer.wait_ready();
    let picture = viewer.picture(&image, (1000, 1000)).expect("made");
    assert_eq!((picture.width, picture.height), (600, 300), "the original");
    assert!(!viewer.waiting());

    let gone = ImageSource {
        path: Some(dir.join("gone.png")),
        bytes: Some(Arc::from(png(60, 30))),
    };
    let image = hosted(8, gone);
    assert!(viewer.picture(&image, (1000, 1000)).is_none());
    viewer.wait_ready();
    let picture = viewer.picture(&image, (1000, 1000)).unwrap();
    assert_eq!((picture.width, picture.height), (60, 30), "the bytes, then");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_resize_keeps_the_last_picture_until_the_new_one_comes() {
    let mut viewer = ImageViewer::default();
    let image = hosted(1, in_memory(png(800, 400)));
    viewer.picture(&image, (400, 400));
    viewer.wait_ready();
    let first = viewer.picture(&image, (400, 400)).unwrap();
    let meanwhile = viewer.picture(&image, (200, 200)).expect("the last one");
    assert_eq!(meanwhile.id, first.id);
    viewer.wait_ready();
    let resized = viewer.picture(&image, (200, 200)).unwrap();
    assert_eq!((resized.width, resized.height), (200, 100));
}

#[test]
fn an_image_that_cannot_be_read_is_not_asked_again() {
    let mut viewer = ImageViewer::default();
    let image = hosted(3, in_memory(b"nope".to_vec()));
    viewer.picture(&image, (100, 100));
    viewer.wait_ready();
    assert!(viewer.picture(&image, (100, 100)).is_none());
    assert!(!viewer.waiting(), "not asked again");
}

#[test]
fn the_picture_is_one_quad_centered_in_the_body() {
    let picture = Picture {
        id: 1,
        width: 100,
        height: 50,
        rgba: Arc::from(vec![0; 100 * 50 * 4]),
    };
    let body = Rectangle::new(Point::new(10.0, 20.0), Size::new(300.0, 150.0));
    let quad = picture_quad(&picture, body);
    assert_eq!((quad.x, quad.y, quad.w, quad.h), (110, 70, 100, 50));
    assert_eq!((quad.fill, quad.u, quad.v), (Fill::Picture, 0, 0));
}

/// Pixel `(x, y)` of RGBA rows `width` wide.
fn pixel_at(pixels: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
    let at = (y * width + x) * 4;
    [pixels[at], pixels[at + 1], pixels[at + 2], pixels[at + 3]]
}

#[test]
fn a_picture_quad_paints_the_scenes_picture_texel_for_pixel() {
    let picture = crate::scene::Picture {
        id: 1,
        width: 2,
        height: 2,
        rgba: [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [9, 9, 9, 0],
        ]
        .concat()
        .into(),
    };
    let mut scene = crate::scene::Scene::default();
    scene.begin(6, 4, [50, 50, 50, 255]);
    scene.quads.push(Quad {
        x: 3,
        y: 1,
        w: 2,
        h: 2,
        color: [255; 4],
        fill: Fill::Picture,
        u: 0,
        v: 0,
        radius: 0,
        motion: Motion::Still,
    });
    let text = crate::text::TextSystem::new();
    let mut pixels = Vec::new();
    crate::raster::paint(&scene, text.atlas(), &mut pixels);
    assert_eq!(
        pixel_at(&pixels, 6, 3, 1),
        [50, 50, 50, 255],
        "no picture: nothing"
    );
    scene.picture = Some(Arc::new(picture));
    crate::raster::paint(&scene, text.atlas(), &mut pixels);
    assert_eq!(pixel_at(&pixels, 6, 3, 1), [255, 0, 0, 255]);
    assert_eq!(pixel_at(&pixels, 6, 4, 1), [0, 255, 0, 255]);
    assert_eq!(pixel_at(&pixels, 6, 3, 2), [0, 0, 255, 255]);
    assert_eq!(pixel_at(&pixels, 6, 4, 2), [50, 50, 50, 255], "transparent");
}
