//! The input box the window draws itself, and typing through an input
//! method (phase 9 of `docs/desktop-native-chat.md`).

use super::native_chat::native;
use super::*;

const NONE: ModifiersState = ModifiersState::empty();

/// A point on row 0 of the input where a press puts the cursor before
/// character `chars`.
fn before_char(stage: &Stage, chars: usize) -> Point {
    let input = stage.shell.painter.chat().input();
    let [x0, y0, x1, y1] = input.row(0).expect("a row painted");
    let y = (y0 + y1) / 2.0;
    let mut x = x0;
    while x < x1 {
        if input.char_at(Point::new(x, y)) == Some(chars) {
            // The chat is painted in the window's pixels.
            return Point::new(x, y);
        }
        x += 0.5;
    }
    panic!("no place before character {chars}");
}

fn typed_from_window(stage: &mut Stage, text: &str) {
    let mut buffer = [0; 4];
    for c in text.chars() {
        let press = Press::typing(c.encode_utf8(&mut buffer));
        stage.shell.key_from_window(&press, stage.now);
    }
}

#[test]
fn typed_text_is_drawn_by_the_window_with_its_caret() {
    let mut stage = native();
    stage.type_text("hello there");
    stage.draw();
    let tui = &stage.shell.tabs.front().tui;
    let input = tui.hosted_input().expect("handed over");
    assert_eq!(input.rows[0].text(), "hello there");
    assert!(
        !stage.shell.text().contains("hello there"),
        "not in the cells"
    );
    assert!(stage.shell.wants_ime());
    let (caret, _) = stage.shell.ime_area().expect("a caret");
    let [x0, _, x1, _] = stage.shell.painter.chat().input().row(0).unwrap();
    assert!(caret.x > x0 && caret.x < x1, "the caret is after the text");
}

#[test]
fn a_press_on_the_text_moves_the_cursor_there() {
    let mut stage = native();
    stage.type_text("hello world");
    stage.draw();
    let at = before_char(&stage, 3);
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.type_text("X");
    assert_eq!(stage.shell.tabs.front().tui.input(), "helXlo world");
}

#[test]
fn composed_text_shows_and_is_typed_once_committed() {
    let mut stage = native();
    stage.shell.ime_preedit("\u{306b}".to_string(), Some(3));
    stage.draw();
    assert_eq!(stage.shell.tabs.front().tui.input(), "", "not typed yet");
    // Keys while composing are the input method's.
    typed_from_window(&mut stage, "n");
    assert_eq!(stage.shell.tabs.front().tui.input(), "");
    stage.shell.ime_preedit(String::new(), None);
    stage.shell.ime_commit("\u{65e5}\u{672c}", stage.now);
    assert_eq!(stage.shell.tabs.front().tui.input(), "\u{65e5}\u{672c}");
}

#[test]
fn a_commit_of_what_a_key_just_typed_is_not_typed_again() {
    let mut stage = native();
    typed_from_window(&mut stage, "a");
    stage.shell.ime_commit("a", stage.now);
    typed_from_window(&mut stage, "b");
    stage.shell.ime_commit("c", stage.now);
    assert_eq!(stage.shell.tabs.front().tui.input(), "abc");
    stage.key(NONE, Press::of(NamedKey::Backspace));
    assert_eq!(stage.shell.tabs.front().tui.input(), "ab");
}

#[test]
fn a_dropped_file_is_a_chip_in_the_drawn_text() {
    let dir = std::env::temp_dir().join(format!("aura-native-input-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("notes.md");
    std::fs::write(&path, "# notes").unwrap();
    let mut stage = native();
    stage.shell.path_dropped(&path);
    stage.draw();
    let tui = &stage.shell.tabs.front().tui;
    assert_eq!(tui.attached_count(), 1);
    let row = &tui.hosted_input().unwrap().rows[0];
    let chip = row.chips.first().expect("a chip").clone();
    assert_eq!(&row.text()[chip], "[file 1]");
    assert!(stage.shell.text().contains("ATTACHED"), "the strip stays");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_waiting_images_thumbnail_is_painted_in_the_strip() {
    let mut stage = native();
    let image = image::RgbaImage::from_pixel(40, 30, image::Rgba([10, 10, 200, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    stage
        .shell
        .tabs
        .front_mut()
        .tui
        .attach_image(png.get_ref())
        .unwrap();
    stage.draw();
    assert_eq!(stage.shell.tabs.front().tui.pending_thumbs().len(), 1);
    // The strip's image may be asked for only on the frame after it is
    // pending.
    stage.shell.dirty = true;
    stage.draw();
    stage.land_thumbnails();
    // The strip slides up out of the input box's rule first.
    stage.now += aura_ui::design::FOLD;
    stage.shell.dirty = true;
    let scene = stage.shell.frame(stage.now).clone();
    let blue = (scene.quads.iter())
        .filter(|quad| quad.fill == crate::scene::Fill::Image)
        .count();
    assert!(blue >= 2, "the sent image and the waiting one: {blue}");
}

#[test]
fn the_selected_input_is_black_on_the_accent() {
    let mut stage = native();
    let accent = crate::geom::rgba(stage.shell.palette.accent);
    let ink = crate::geom::rgba(stage.shell.palette.on_text_selection);
    stage.type_text("select me");
    let painted = |stage: &mut Stage| {
        stage.shell.dirty = true;
        let scene = stage.shell.frame(stage.now).clone();
        let fills = (scene.quads.iter())
            .filter(|quad| quad.fill == crate::scene::Fill::Solid && quad.color == accent)
            .count();
        let inked = (scene.quads.iter())
            .filter(|quad| quad.fill == crate::scene::Fill::Mask && quad.color[..3] == ink[..3])
            .count();
        (fills, inked)
    };
    let before = painted(&mut stage);
    stage.key(ModifiersState::CONTROL, Press::chord("a", "a", "\u{1}"));
    let input = stage.shell.tabs.front().tui.input().to_string();
    assert_eq!(input, "select me", "no `a` typed");
    let after = painted(&mut stage);
    assert!(after.0 > before.0, "the accent under the text");
    assert!(after.1 >= before.1 + 8, "its letters in black: {after:?}");
}
