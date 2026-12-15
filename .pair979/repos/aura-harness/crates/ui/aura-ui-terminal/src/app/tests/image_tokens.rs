//! The input's attachment tokens as one object: one key deletes a
//! token and its image, the cursor steps over it, a selection takes it
//! whole, its remove button takes every copy, and a click opens it.

use super::*;
use crate::events::AttachmentKind;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nimage";

fn paste_image(app: &mut App) {
    app.paste_clipboard(Ok(crate::clipboard::Clipboard::Image(PNG.to_vec())));
}

fn key(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    app.handle_key(KeyEvent::new(code, modifiers));
}

fn press(app: &mut App, code: KeyCode) {
    key(app, code, KeyModifiers::NONE);
}

/// The images waiting, as the strip and the count each see them.
fn waiting(app: &App) -> (usize, usize, usize) {
    (
        app.input.images.len(),
        app.attached_images(),
        app.pending_previews().len(),
    )
}

/// `see [image 1] here`, the cursor at the end.
fn one_token() -> App {
    let mut app = App::new();
    type_keys(&mut app, "see");
    paste_image(&mut app);
    type_keys(&mut app, "here");
    assert_eq!(app.input(), "see [image 1] here");
    app
}

#[test]
fn one_backspace_after_a_token_takes_it_and_its_image() {
    let mut app = one_token();
    app.input.cursor_pos = "see [image 1]".len();
    press(&mut app, KeyCode::Backspace);
    assert_eq!(app.input(), "see  here");
    assert_eq!(app.cursor_pos(), 4);
    assert_eq!(waiting(&app), (0, 0, 0), "the preview went with it");
}

#[test]
fn one_delete_before_a_token_takes_it_and_its_image() {
    let mut app = one_token();
    app.input.cursor_pos = "see ".len();
    press(&mut app, KeyCode::Delete);
    assert_eq!(app.input(), "see  here");
    assert_eq!(app.cursor_pos(), 4);
    assert_eq!(waiting(&app), (0, 0, 0));
}

#[test]
fn the_blank_after_a_token_is_a_character_of_its_own() {
    let mut app = one_token();
    app.input.cursor_pos = "see [image 1] ".len();
    press(&mut app, KeyCode::Backspace);
    assert_eq!(app.input(), "see [image 1]here");
    assert_eq!(waiting(&app), (1, 1, 1));
}

#[test]
fn the_cursor_steps_over_a_token_as_one_character() {
    let mut app = one_token();
    let (before, after) = ("see ".len(), "see [image 1]".len());
    app.input.cursor_pos = after;
    press(&mut app, KeyCode::Left);
    assert_eq!(app.cursor_pos(), before);
    press(&mut app, KeyCode::Right);
    assert_eq!(app.cursor_pos(), after);
    key(&mut app, KeyCode::Left, KeyModifiers::CONTROL);
    assert_eq!(app.cursor_pos(), before, "a word move too");
    key(&mut app, KeyCode::Right, KeyModifiers::ALT);
    assert_eq!(app.cursor_pos(), after);
}

#[test]
fn text_typed_at_a_token_goes_beside_it_never_inside() {
    let mut app = one_token();
    // A cursor left inside the token, as nothing but a stale offset
    // could leave it, types at the nearer edge.
    app.input.cursor_pos = "see [im".len();
    type_keys(&mut app, "x");
    assert_eq!(app.input(), "see x[image 1] here");
    assert_eq!(waiting(&app), (1, 1, 1));
}

#[test]
fn a_click_inside_a_token_puts_the_cursor_at_its_nearer_edge() {
    let mut app = one_token();
    app.set_input_cursor(6);
    assert_eq!(app.cursor_pos(), 4, "`see [i|mage 1]` is nearer the start");
    app.set_input_cursor(11);
    assert_eq!(app.cursor_pos(), 13);
    app.set_input_cursor(2);
    assert_eq!(app.cursor_pos(), 2, "plain text is untouched");
}

#[test]
fn deleting_a_selection_takes_its_tokens_and_their_images() {
    let mut app = one_token();
    key(&mut app, KeyCode::Char('a'), KeyModifiers::CONTROL);
    press(&mut app, KeyCode::Backspace);
    assert_eq!(app.input(), "");
    assert_eq!(waiting(&app), (0, 0, 0));

    let mut app = one_token();
    key(&mut app, KeyCode::Char('a'), KeyModifiers::CONTROL);
    assert!(app.cut_input_selection());
    assert_eq!(app.input(), "");
    assert_eq!(waiting(&app), (0, 0, 0), "a cut takes them too");
}

#[test]
fn the_remove_button_takes_every_copy_of_its_token() {
    let mut app = App::new();
    paste_image(&mut app);
    type_keys(&mut app, "and again ");
    let chip = "[image 1]";
    for c in chip.chars() {
        app.handle_key(KeyEvent::from(KeyCode::Char(c)));
    }
    assert_eq!(app.input(), "[image 1] and again [image 1]");
    assert!(app.remove_attachment(AttachmentKind::Image, 1));
    assert_eq!(app.input(), "and again ");
    assert_eq!(waiting(&app), (0, 0, 0));
}

#[test]
fn several_images_with_text_around_them_send_exactly_those_left() {
    let (tx, mut rx) = mpsc::channel(8);
    let mut app = App::new().with_event_sender(tx);
    type_keys(&mut app, "a");
    paste_image(&mut app);
    type_keys(&mut app, "b");
    paste_image(&mut app);
    type_keys(&mut app, "c");
    paste_image(&mut app);
    type_keys(&mut app, "d");
    assert_eq!(app.input(), "a [image 1] b [image 2] c [image 3] d");
    // Take the middle one: before `[image 2]`'s blank, one Backspace.
    app.input.cursor_pos = "a [image 1] b [image 2]".len();
    press(&mut app, KeyCode::Backspace);
    assert_eq!(app.input(), "a [image 1] b  c [image 3] d");
    assert_eq!(app.attached_images(), 2);
    let labels: Vec<usize> = app.pending_previews().iter().map(|(l, _)| *l).collect();
    assert_eq!(labels, [1, 3], "the others keep their numbers");
    paste_image(&mut app);
    assert!(app.input().contains("[image 4]"), "{}", app.input());
    press(&mut app, KeyCode::Enter);
    match rx.try_recv() {
        Ok(UiEvent::UserMessage { attachments, .. }) => {
            let labels: Vec<usize> = attachments.iter().map(|a| a.label).collect();
            assert_eq!(labels, [1, 3, 4]);
        }
        other => panic!("no message sent: {other:?}"),
    }
}

#[test]
fn a_chip_typed_again_brings_no_image_back() {
    let mut app = one_token();
    app.input.cursor_pos = "see [image 1]".len();
    press(&mut app, KeyCode::Backspace);
    app.input.cursor_pos = 4;
    type_keys(&mut app, "[image 1]");
    assert_eq!(app.input(), "see [image 1] here");
    assert_eq!(waiting(&app), (0, 0, 0));
    assert!(app.input_tokens().is_empty(), "plain text, not a token");
}

#[test]
fn a_token_click_opens_its_image() {
    let mut app = one_token();
    assert_eq!(app.input_token_at(3), None, "the blank before it");
    assert_eq!(app.input_token_at(4), Some(1));
    assert_eq!(app.input_token_at(12), Some(1));
    assert_eq!(app.input_token_at(13), None);
    assert!(!app.open_input_token(1));
    assert!(app.detail_view().is_none());
    assert!(app.open_input_token(7));
    assert_eq!(
        app.image_viewer_position(),
        Some((0, 1)),
        "the image viewer, at the token's image"
    );
    assert!(app.detail_view().is_none(), "not a panel view");
    assert_eq!(app.input(), "see [image 1] here", "the text is untouched");
}

#[test]
fn a_file_token_is_atomic_but_opens_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.md");
    std::fs::write(&path, "# notes").unwrap();
    let mut app = App::new();
    app.attach_path(&path).unwrap();
    assert_eq!(app.input(), "[file 1] ");
    assert_eq!(app.input_token_at(2), None);
    app.input.cursor_pos = "[file 1]".len();
    press(&mut app, KeyCode::Backspace);
    assert_eq!(app.input(), " ");
    assert_eq!(app.attached_count(), 0);
}

#[test]
fn tokens_are_not_live_while_the_input_asks_for_a_path() {
    let mut app = one_token();
    app.ask_attach_path();
    type_keys(&mut app, "[image 1]");
    assert!(app.input_tokens().is_empty());
    press(&mut app, KeyCode::Backspace);
    assert_eq!(app.input(), "[image 1");
    assert_eq!(app.input.images.len(), 1, "the draft's image stays");
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.input(), "see [image 1] here");
    assert_eq!(waiting(&app), (1, 1, 1));
}
