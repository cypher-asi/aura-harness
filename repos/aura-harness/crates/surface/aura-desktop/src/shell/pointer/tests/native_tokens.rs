//! The input's attachment tokens in the input the window draws: in the
//! accent, a press opens the image, one Backspace takes the token and
//! its thumbnail, and the pointer is a hand over one.

use super::native_chat::native;
use super::*;

const NONE: ModifiersState = ModifiersState::empty();

fn png() -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(40, 30, image::Rgba([10, 200, 10, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    png.into_inner()
}

/// The input reading `see [image 1] `, the cursor at its end.
fn with_token() -> Stage {
    let mut stage = native();
    stage.type_text("see");
    stage
        .shell
        .tabs
        .front_mut()
        .tui
        .attach_image(&png())
        .unwrap();
    stage.draw();
    assert_eq!(stage.shell.tabs.front().tui.input(), "see [image 1] ");
    stage
}

/// A point on row 0 of the input where `wanted` holds.
fn point_where(stage: &Stage, wanted: impl Fn(Point) -> bool) -> Point {
    let input = stage.shell.painter.chat().input();
    let [x0, y0, x1, y1] = input.row(0).expect("a row painted");
    let y = (y0 + y1) / 2.0;
    let mut x = x0;
    while x < x1 {
        if wanted(Point::new(x, y)) {
            return Point::new(x, y);
        }
        x += 0.5;
    }
    panic!("no such point on the input's row");
}

/// A point over the input's chip: the window's pixels, as the chat is
/// painted in them.
fn on_token(stage: &Stage) -> Point {
    let input = stage.shell.painter.chat().input();
    point_where(stage, |at| input.chip_at(at).is_some())
}

/// How many glyphs the frame inks in the accent.
fn accent_glyphs(stage: &mut Stage) -> usize {
    let accent = crate::geom::rgba(stage.shell.palette.accent);
    stage.shell.dirty = true;
    let scene = stage.shell.frame(stage.now).clone();
    (scene.quads.iter())
        .filter(|quad| quad.fill == crate::scene::Fill::Mask && quad.color[..3] == accent[..3])
        .count()
}

#[test]
fn a_token_is_painted_in_the_accent_and_a_typed_chip_is_not() {
    let mut stage = native();
    stage.type_text("see [image 1] ");
    let typed = accent_glyphs(&mut stage);
    let mut stage = with_token();
    let token = accent_glyphs(&mut stage);
    assert!(
        token >= typed + 8,
        "the token's glyphs: {typed} then {token}"
    );
}

#[test]
fn a_press_on_a_token_opens_its_image_and_leaves_the_cursor() {
    let mut stage = with_token();
    let cursor = stage.shell.tabs.front().tui.cursor_pos();
    let at = on_token(&stage);
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(
        tui.image_viewer_position(),
        Some((1, 2)),
        "the image viewer at the token's image, after the chat's sent one"
    );
    assert_eq!(tui.cursor_pos(), cursor, "the cursor stayed");
    assert_eq!(tui.input(), "see [image 1] ");
}

#[test]
fn a_press_on_plain_text_still_moves_the_cursor() {
    let mut stage = with_token();
    let input = stage.shell.painter.chat().input();
    let at = point_where(&stage, |at| input.char_at(at) == Some(1));
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    let tui = &stage.shell.tabs.front().tui;
    assert!(tui.image_viewer_position().is_none());
    assert_eq!(tui.cursor_pos(), 1);
}

#[test]
fn backspace_takes_the_token_and_its_thumbnail_together() {
    let mut stage = with_token();
    assert_eq!(stage.shell.tabs.front().tui.pending_thumbs().len(), 1);
    // The blank after the token, then the token in one key.
    stage.key(NONE, Press::of(NamedKey::Backspace));
    stage.key(NONE, Press::of(NamedKey::Backspace));
    stage.draw();
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.input(), "see ");
    assert_eq!(tui.attached_images(), 0);
    assert!(tui.pending_thumbs().is_empty(), "the thumbnail went too");
}

#[test]
fn the_pointer_is_a_hand_over_a_token() {
    let mut stage = with_token();
    let at = on_token(&stage);
    stage.shell.pointer_moved(at);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer);
    let input = stage.shell.painter.chat().input();
    let plain = point_where(&stage, |at| input.char_at(at) == Some(1));
    stage.shell.pointer_moved(plain);
    assert_ne!(stage.shell.cursor_icon(), CursorIcon::Pointer);
}
