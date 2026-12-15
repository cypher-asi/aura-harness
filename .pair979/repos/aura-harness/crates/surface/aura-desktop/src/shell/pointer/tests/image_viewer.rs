//! The image viewer in the window: a click on a chat image opens the
//! App's viewer, the window paints the original at the screen's pixels
//! in its lightbox, never enlarged, and the arrows and Esc reach it.

use super::native_chat::{click, native, spot};
use super::*;
use crate::chat::hits::ChatHit;
use crate::scene::{Fill, Scene};
use aura_core_types::attachments::AttachmentKind;
use aura_ui::events::{AttachmentView, MessageData, MessageRole, UploadState};
use std::sync::Arc;

/// A PNG `width` × `height` in one color.
fn png(width: u32, height: u32) -> Arc<[u8]> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([30, 60, 200, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    Arc::from(bytes.into_inner())
}

/// The stage of [`native`] with a second message carrying a large image.
fn two_images() -> Stage {
    let mut stage = native();
    let mut sent = MessageData::new(MessageRole::User, "and [image 1]");
    sent.attachments = vec![AttachmentView {
        upload_id: None,
        kind: AttachmentKind::Image,
        name: "big.png".to_string(),
        media_type: "image/png".to_string(),
        bytes: 1,
        label: 1,
        workspace_path: String::new(),
        local_path: None,
        preview: Some(png(2000, 1500)),
        state: UploadState::Stored,
    }];
    stage.shell.commands([UiCommand::ShowMessage(sent)]);
    stage.draw();
    // From the top: at the end the message just sent heads the view, the
    // first image above it.
    stage.shell.tabs.front_mut().tui.scroll_up(10_000);
    stage.draw();
    stage.draw();
    stage
}

/// The frame once the viewer's picture is made.
fn painted(stage: &mut Stage) -> Scene {
    stage.shell.dirty = true;
    stage.shell.frame(stage.now);
    stage.shell.painter.wait_for_picture();
    stage.shell.dirty = true;
    stage.shell.frame(stage.now).clone()
}

/// The room the lightbox gives the image, in the window's pixels.
fn body_pixels(stage: &Stage) -> (f32, f32) {
    let room = crate::viewer::room(stage.shell.window, stage.shell.metrics);
    (room.width, room.height)
}

fn press(stage: &mut Stage, key: NamedKey) {
    stage.key(ModifiersState::empty(), Press::of(key));
}

/// Where the viewer is, while it is open.
fn position(stage: &Stage) -> Option<(usize, usize)> {
    stage.shell.tabs.front().tui.image_viewer_position()
}

/// Check `picture` is as large as the viewer's body allows, its shape
/// kept, never past it.
fn fills_the_body(stage: &Stage, picture: &crate::scene::Picture) {
    let (width, height) = body_pixels(stage);
    #[allow(clippy::cast_precision_loss)]
    let (w, h) = (picture.width as f32, picture.height as f32);
    assert!(
        w <= width && h <= height,
        "fits the body: {w}×{h} in {width}×{height}"
    );
    assert!(
        (width - w).abs() <= 1.0 || (height - h).abs() <= 1.0,
        "as large as the body allows: {w}×{h} in {width}×{height}"
    );
    assert!((w / h - 4.0 / 3.0).abs() < 0.02, "its shape kept");
}

#[test]
fn a_clicked_image_shows_sharp_the_arrows_step_and_esc_closes() {
    let mut stage = two_images();
    let first = spot(&stage, |hit| {
        matches!(hit, ChatHit::Attachment { index: 0, .. })
    });
    click(&mut stage, first);
    assert_eq!(position(&stage), Some((0, 2)));

    let scene = painted(&mut stage);
    let picture = scene.picture.clone().expect("the picture");
    assert_eq!(
        (picture.width, picture.height),
        (64, 48),
        "small: shown 1:1"
    );
    let quads: Vec<_> = (scene.quads.iter())
        .filter(|quad| quad.fill == Fill::Picture)
        .collect();
    assert_eq!(quads.len(), 1);
    assert_eq!((quads[0].w, quads[0].h), (64, 48));

    press(&mut stage, NamedKey::ArrowRight);
    assert_eq!(position(&stage), Some((1, 2)));
    let scene = painted(&mut stage);
    let picture = scene.picture.clone().expect("the large picture");
    fills_the_body(&stage, &picture);

    press(&mut stage, NamedKey::ArrowRight);
    assert_eq!(position(&stage), Some((1, 2)), "the last image: it stops");
    press(&mut stage, NamedKey::Escape);
    assert_eq!(position(&stage), None);
    stage.shell.dirty = true;
    stage.shell.frame(stage.now);
    stage.now += aura_ui::design::FOLD + std::time::Duration::from_millis(1);
    stage.shell.dirty = true;
    assert!(
        stage.shell.frame(stage.now).picture.is_none(),
        "gone with it"
    );
}
