//! The input's text and the ATTACHED strip's thumbnails handed over
//! while the front end hosts the chat.

use super::tests::{chat, draw, text_of};
use super::*;
use crate::app::HoverTarget;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use std::sync::Arc;

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
}

fn png() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 10, 10, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).unwrap();
    png.into_inner()
}

fn mouse(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16)) {
    app.handle_mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
}

#[test]
fn the_typed_text_is_handed_over_and_its_cells_left_blank() {
    let mut app = chat();
    app.set_host_chat(true);
    typed(&mut app, "look at this");
    let buffer = draw(&mut app);
    let input = app.hosted_input().expect("handed over");
    assert_eq!(input.rows.len(), 1);
    assert_eq!(input.rows[0].text(), "look at this");
    assert_eq!(input.caret, Some((0, "look at this".len())));
    assert!(
        !text_of(&buffer).contains("look at this"),
        "its cells are blank"
    );

    app.set_host_chat(false);
    let buffer = draw(&mut app);
    assert!(app.hosted_input().is_none());
    assert!(text_of(&buffer).contains("look at this"));
}

#[test]
fn the_placeholder_and_chips_are_handed_over() {
    let mut app = chat();
    app.set_host_chat(true);
    draw(&mut app);
    let input = app.hosted_input().unwrap();
    assert_eq!(input.placeholder.as_deref(), Some("Add a follow-up"));
    app.attach_image(&png()).unwrap();
    typed(&mut app, " here");
    draw(&mut app);
    let row = &app.hosted_input().unwrap().rows[0];
    let text = row.text();
    let chip = row.chips.first().expect("a chip").clone();
    assert_eq!(&text[chip], "[image 1]");
}

#[test]
fn a_click_on_the_text_puts_the_cursor_where_the_front_end_says() {
    let mut app = chat();
    app.set_host_chat(true);
    typed(&mut app, "h\u{e9}llo");
    app.set_input_cursor(2);
    draw(&mut app);
    assert_eq!(app.hosted_input().unwrap().caret, Some((0, 3)));
    app.set_input_cursor(99);
    draw(&mut app);
    assert_eq!(app.hosted_input().unwrap().caret, Some((0, 6)));
}

#[test]
fn the_strips_thumbnails_are_handed_over_and_its_buttons_still_work() {
    let mut app = chat();
    app.set_host_chat(true);
    app.attach_image(&png()).unwrap();
    draw(&mut app);
    let thumbs = app.pending_thumbs();
    assert_eq!(thumbs.len(), 1);
    assert!(!thumbs[0].cells.is_empty());
    assert!(Arc::strong_count(&thumbs[0].image) > 1);
    // The remove button keeps its hover and its click.
    let (area, kind, label) = app.chat.pending_remove_areas[0];
    mouse(&mut app, MouseEventKind::Moved, (area.x, area.y));
    assert_eq!(
        app.hover(),
        Some(HoverTarget::RemoveAttachment(kind, label))
    );
    mouse(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (area.x, area.y),
    );
    mouse(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (area.x, area.y),
    );
    draw(&mut app);
    assert!(app.pending_thumbs().is_empty(), "the image was removed");
}

#[test]
fn the_attach_button_keeps_its_hover_and_asks_for_files() {
    let mut app = chat();
    app.set_host_chat(true);
    draw(&mut app);
    let plus = app.areas.input_attach.expect("the + is drawn");
    mouse(&mut app, MouseEventKind::Moved, (plus.x, plus.y));
    assert_eq!(app.hover(), Some(HoverTarget::AttachButton));
    mouse(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (plus.x, plus.y),
    );
    mouse(
        &mut app,
        MouseEventKind::Up(MouseButton::Left),
        (plus.x, plus.y),
    );
    assert!(app.take_attach_request());
}

#[test]
fn the_attach_buttons_second_cell_lights_and_clicks_too() {
    // The desktop draws the `+` icon across the button's cell and the
    // next, so a press on its right half is a press on the button.
    let mut app = chat();
    app.set_host_chat(true);
    draw(&mut app);
    let plus = app.areas.input_attach.expect("the + is drawn");
    // A small button: its padding, the `+`, and the cell after it.
    assert_eq!(plus.width, 3);
    let right = (plus.x + 2, plus.y);
    mouse(&mut app, MouseEventKind::Moved, right);
    assert_eq!(app.hover(), Some(HoverTarget::AttachButton));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), right);
    assert!(app.take_attach_request());
}

#[test]
fn the_attach_path_prompt_is_handed_over_too() {
    let mut app = chat();
    app.set_host_chat(true);
    app.ask_attach_path();
    typed(&mut app, "/tmp/a.png");
    let buffer = draw(&mut app);
    let input = app.hosted_input().expect("handed over");
    assert_eq!(input.rows[0].text(), "/tmp/a.png");
    assert!(
        text_of(&buffer).contains(crate::app::ATTACH_PROMPT.trim()),
        "the prompt stays"
    );
}

#[test]
fn the_input_is_drawn_into_only_where_nothing_covers_it() {
    let mut app = chat();
    app.set_host_chat(true);
    typed(&mut app, "words");
    draw(&mut app);
    let text = app.hosted_input().unwrap().text;
    let open: u32 = app.input_clip().iter().map(|r| r.area()).sum();
    assert_eq!(open, text.area(), "all of it is open");
}

#[test]
fn the_terminals_typed_text_is_set_in_the_terminals_face() {
    use crate::app::{ChatTab, PaneTab};
    use crate::view::chat::{InputFace, InputRow};

    let mut app = chat();
    app.set_host_chat(true);
    draw(&mut app);
    let input = app.hosted_input().expect("handed over");
    assert_eq!(input.face, InputFace::Prose, "the chat's draft is prose");

    app.select_pane_tab(PaneTab::Chat(ChatTab::Terminal));
    assert_eq!(app.chat_tab(), ChatTab::Terminal);
    typed(&mut app, "ls -la");
    draw(&mut app);
    let input = app.hosted_input().expect("handed over");
    let typed: String = input.rows.iter().map(InputRow::text).collect();
    assert_eq!(typed, "ls -la", "{input:?}");
    assert_eq!(
        input.face,
        InputFace::Terminal,
        "what is typed into the terminal looks like its output"
    );
}

#[test]
fn the_selected_text_is_handed_over_as_bytes_of_its_row() {
    let mut app = chat();
    app.set_host_chat(true);
    typed(&mut app, "héllo");
    draw(&mut app);
    let input = app.hosted_input().expect("handed over");
    assert_eq!(input.rows[0].selected, None);
    app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    draw(&mut app);
    let input = app.hosted_input().expect("handed over");
    assert_eq!(input.rows[0].selected, Some(0.."héllo".len()));
    let spans = &input.rows[0].spans;
    assert_eq!(spans.len(), 1, "not split: the front end shades it");
    let text = crate::Theme::cyber().colors.text;
    assert_eq!(spans[0].style.fg, Some(text), "in the text's own color");
}
