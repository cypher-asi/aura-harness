//! The image viewer: what opens it, the gallery's order, the arrows and
//! where they stop, every way it closes, and what it hands a front end
//! that draws the image itself.

use super::GalleryOrigin;
use crate::app::{App, AppState, Dialog};
use crate::components::{Message, MessageRole};
use crate::events::{AttachmentKind, AttachmentView, UploadState};
use crate::graphics::PlacementSlot;
use crate::view::chat::ChatAction;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::backend::TestBackend;
use ratatui::layout::Rect;
use ratatui::Terminal;
use std::sync::Arc;

/// A PNG `width` × `height`.
pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([200, 10, 10, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// A sent image attachment named `name` with its bytes in memory.
fn sent_image(name: &str, label: usize) -> AttachmentView {
    AttachmentView {
        upload_id: None,
        kind: AttachmentKind::Image,
        name: name.to_string(),
        media_type: "image/png".to_string(),
        bytes: 100,
        label,
        workspace_path: String::new(),
        local_path: None,
        preview: Some(Arc::from(png(40, 20))),
        state: UploadState::Stored,
    }
}

/// The id of the message `back` from the newest.
fn message_id(app: &App, back: usize) -> u64 {
    app.messages[app.messages.len() - 1 - back].version().0
}

/// `sent` messages with an image each, the viewer opened at image `at`.
pub(crate) fn open_viewer(app: &mut App, sent: usize, at: usize) {
    for n in 0..sent {
        let message = Message::new(MessageRole::User, "[image 1]")
            .with_attachments(vec![sent_image(&format!("{n}.png"), 1)]);
        app.add_message(message);
    }
    let message = message_id(app, sent - 1 - at);
    assert!(app.open_gallery_at(GalleryOrigin::Sent {
        message,
        attachment: 0
    }));
}

fn draw(app: &mut App) {
    let theme = crate::Theme::by_name("cyber");
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, app, &theme))
        .unwrap();
}

fn key(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn press(app: &mut App, (column, row): (u16, u16)) {
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
}

fn cell_of(rect: Rect) -> (u16, u16) {
    (rect.x + rect.width / 2, rect.y)
}

#[test]
fn the_gallery_is_the_chats_images_in_order_then_the_inputs() {
    let mut app = App::new();
    let file = AttachmentView {
        kind: AttachmentKind::File,
        media_type: "text/plain".to_string(),
        ..sent_image("notes.txt", 1)
    };
    let first = Message::new(MessageRole::User, "[image 1] [file 1] [image 2]")
        .with_attachments(vec![sent_image("a.png", 1), file, sent_image("b.png", 2)]);
    app.add_message(first);
    app.add_message(Message::new(MessageRole::Assistant, "nice"));
    let failed = AttachmentView {
        state: UploadState::Failed("disk full".to_string()),
        ..sent_image("lost.png", 1)
    };
    let second = Message::new(MessageRole::User, "[image 1] [image 2]")
        .with_attachments(vec![sent_image("c.png", 1), failed]);
    app.add_message(second);
    app.attach_image(&png(8, 8)).unwrap();

    assert!(app.open_gallery_at(GalleryOrigin::Pending { label: 1 }));
    assert_eq!(app.state(), AppState::ShowingImage);
    assert_eq!(app.image_viewer_position(), Some((3, 4)));
    let names: Vec<String> = (0..4)
        .rev()
        .map(|_| {
            let name = app.image_viewer_image().unwrap().name.clone();
            app.previous_image();
            name
        })
        .collect();
    assert_eq!(names, ["image-1.png", "c.png", "b.png", "a.png"]);

    let message = message_id(&app, 2);
    assert!(app.open_gallery_at(GalleryOrigin::Sent {
        message,
        attachment: 2
    }));
    assert_eq!(app.image_viewer_position(), Some((1, 4)), "b.png");
    assert!(
        !app.open_gallery_at(GalleryOrigin::Sent {
            message,
            attachment: 1
        }),
        "a file is not an image"
    );
}

#[test]
fn the_arrows_step_and_stop_at_both_ends() {
    let mut app = App::new();
    open_viewer(&mut app, 3, 1);
    key(&mut app, KeyCode::Right);
    assert_eq!(app.image_viewer_position(), Some((2, 3)));
    key(&mut app, KeyCode::Right);
    assert_eq!(
        app.image_viewer_position(),
        Some((2, 3)),
        "stops at the last"
    );
    assert!(!app.next_image());
    key(&mut app, KeyCode::Left);
    key(&mut app, KeyCode::Left);
    assert_eq!(app.image_viewer_position(), Some((0, 3)));
    key(&mut app, KeyCode::Left);
    assert_eq!(
        app.image_viewer_position(),
        Some((0, 3)),
        "stops at the first"
    );
    assert!(!app.previous_image());
    key(&mut app, KeyCode::End);
    assert_eq!(app.image_viewer_position(), Some((2, 3)));
    key(&mut app, KeyCode::Home);
    assert_eq!(app.image_viewer_position(), Some((0, 3)));
    assert_eq!(app.state(), AppState::ShowingImage, "no key closed it");
}

#[test]
fn esc_and_q_close_it() {
    for code in [KeyCode::Esc, KeyCode::Char('q')] {
        let mut app = App::new();
        open_viewer(&mut app, 1, 0);
        key(&mut app, code);
        assert_eq!(app.state(), AppState::Idle, "{code:?}");
        assert_eq!(app.image_viewer_position(), None);
        assert_eq!(app.dialog(), None);
    }
}

#[test]
fn the_x_the_arrows_and_a_press_outside_work_with_the_pointer() {
    let mut app = App::new();
    open_viewer(&mut app, 3, 0);
    draw(&mut app);
    let buttons = app.gallery().unwrap().buttons;
    let (previous, next) = (buttons.previous.unwrap(), buttons.next.unwrap());
    press(&mut app, cell_of(previous));
    assert_eq!(
        app.image_viewer_position(),
        Some((0, 3)),
        "the first: none before"
    );
    press(&mut app, cell_of(next));
    assert_eq!(app.image_viewer_position(), Some((1, 3)));
    draw(&mut app);
    press(&mut app, cell_of(previous));
    assert_eq!(app.image_viewer_position(), Some((0, 3)));

    draw(&mut app);
    let close = app.gallery().unwrap().buttons.close.expect("an X");
    let frame = app.modal_area().unwrap().frame;
    assert_eq!(close.y, frame.y, "on the top border");
    press(&mut app, cell_of(close));
    assert_eq!(app.dialog(), None, "the X closes it");

    open_viewer(&mut app, 1, 0);
    draw(&mut app);
    let frame = app.modal_area().unwrap().frame;
    assert!(frame.x > 0, "the box leaves the screen's margin");
    press(&mut app, (0, 0));
    assert_eq!(app.dialog(), None, "a press outside closes it");
}

#[test]
fn the_box_fills_the_screen_and_names_the_image_and_its_place() {
    let mut app = App::new();
    open_viewer(&mut app, 3, 1);
    let theme = crate::Theme::by_name("cyber");
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, &mut app, &theme))
        .unwrap();
    let frame = app.modal_area().unwrap().frame;
    assert_eq!(
        (frame.width, frame.height),
        (96, 28),
        "all the room there is"
    );
    let buffer = terminal.backend().buffer();
    let row = |y: u16| -> String { (0..100).map(|x| buffer[(x, y)].symbol()).collect() };
    let top = row(frame.y);
    assert!(top.contains(" 1.png "), "{top}");
    assert!(top.contains(" 2 of 3 "), "{top}");
    let bottom = row(frame.bottom() - 1);
    assert!(
        bottom.contains("\u{2039}  PNG \u{b7} 100 B  \u{203a}"),
        "{bottom}"
    );
}

#[test]
fn the_terminal_draws_the_image_and_places_it_for_kitty_only_while_on_top() {
    let mut app = App::new();
    open_viewer(&mut app, 2, 0);
    draw(&mut app);
    let drawn = app.gallery().unwrap().drawn.expect("drawn as cells");
    let body = app.modal_area().unwrap().body;
    assert!(body.contains(drawn.as_position()), "inside the body");
    assert_eq!(app.hosted_image(), None, "the terminal decodes it itself");
    let placements = app.visible_image_placements();
    assert_eq!(placements.len(), 1);
    assert_eq!(
        (placements[0].0, placements[0].1),
        (PlacementSlot::Detail, drawn)
    );

    key(&mut app, KeyCode::Esc);
    draw(&mut app);
    assert!(
        app.visible_image_placements()
            .iter()
            .all(|placement| placement.0 != PlacementSlot::Detail),
        "gone with the viewer"
    );
}

#[test]
fn a_hosted_chat_hands_the_image_and_the_whole_screen_over_while_it_is_on_top() {
    let mut app = App::new();
    app.set_host_chat(true);
    open_viewer(&mut app, 2, 1);
    let theme = crate::Theme::by_name("cyber");
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, &mut app, &theme))
        .unwrap();
    let hosted = app.hosted_image().expect("handed over").clone();
    assert_eq!(hosted.body, Rect::new(0, 0, 100, 30), "the whole screen");
    assert_eq!(hosted.position, (1, 2));
    assert_eq!(hosted.image.name, "1.png");
    assert!(hosted.image.source.bytes.is_some());
    let gallery = app.gallery().unwrap();
    assert_eq!(gallery.drawn, None, "nothing decoded");
    assert_eq!(
        gallery.buttons,
        super::ViewerButtons::default(),
        "no buttons"
    );
    assert_eq!(app.modal_area(), None, "no modal on the grid");
    let buffer = terminal.backend().buffer();
    let screen: String = (0..30)
        .flat_map(|y| (0..100).map(move |x| (x, y)))
        .map(|at| buffer[at].symbol())
        .collect();
    assert!(!screen.contains("1.png"), "no title drawn");
    assert!(!screen.contains("2 of 2"), "no place drawn");
    assert!(
        !app.chat_view()
            .expect("still handed over")
            .doc
            .blocks
            .is_empty(),
        "the conversation stays under it, to be dimmed"
    );

    key(&mut app, KeyCode::Left);
    draw(&mut app);
    assert_eq!(app.hosted_image().unwrap().image.name, "0.png");
    key(&mut app, KeyCode::Esc);
    draw(&mut app);
    assert_eq!(app.hosted_image(), None);
}

#[test]
fn close_image_viewer_closes_only_the_viewer() {
    let mut app = App::new();
    assert!(!app.close_image_viewer(), "nothing open");
    open_viewer(&mut app, 1, 0);
    assert!(app.close_image_viewer());
    assert_eq!(app.dialog(), None);
    app.open_dialog(Dialog::Help);
    assert!(!app.close_image_viewer());
    assert_eq!(app.dialog(), Some(Dialog::Help), "another dialog stays");
}

#[test]
fn a_click_on_a_thumbnail_opens_the_viewer_at_it() {
    let mut app = App::new();
    let message = Message::new(MessageRole::User, "[image 1]")
        .with_attachments(vec![sent_image("sent.png", 1)]);
    let shown = crate::app::images::with_attachment_views(message.clone(), message.attachments());
    app.add_message(shown);
    app.attach_image(&png(8, 8)).unwrap();
    draw(&mut app);

    let (pending, _) = app.chat.pending_image_areas[0];
    press(&mut app, cell_of(pending));
    assert_eq!(app.state(), AppState::ShowingImage);
    assert_eq!(
        app.image_viewer_position(),
        Some((1, 2)),
        "the input's image"
    );
    key(&mut app, KeyCode::Esc);

    draw(&mut app);
    let hit = app.chat.image_hits[0];
    let area = app.areas.chat_text.unwrap();
    let row = area.y + u16::try_from(hit.line - app.chat.first_line).unwrap();
    press(&mut app, (area.x + hit.x, row));
    assert_eq!(app.image_viewer_position(), Some((0, 2)), "the sent image");
    assert_eq!(app.image_viewer_image().unwrap().name, "sent.png");
}

#[test]
fn opening_a_hosted_chats_image_attachment_opens_the_viewer() {
    let mut app = App::new();
    let message = Message::new(MessageRole::User, "[image 1]")
        .with_attachments(vec![sent_image("shot.png", 1)]);
    app.add_message(message);
    app.set_host_chat(true);
    draw(&mut app);
    let block = app.chat_view().unwrap().doc.blocks[0].id;
    assert!(app.chat_action(ChatAction::OpenAttachment { block, index: 0 }));
    assert_eq!(app.dialog(), Some(Dialog::Image));
    assert_eq!(app.image_viewer_image().unwrap().name, "shot.png");
    assert!(app.chat.opened_links.is_empty(), "no folder shown");
}

#[test]
fn an_image_read_back_opens_its_original_not_its_thumbnail() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("big.png");
    std::fs::write(&original, png(64, 32)).unwrap();
    let mut app = App::new();
    let view = AttachmentView {
        local_path: Some(original.clone()),
        ..sent_image("big.png", 1)
    };
    app.add_message(Message::new(MessageRole::User, "[image 1]").with_attachments(vec![view]));
    open_viewer_at_newest(&mut app);
    let source = &app.image_viewer_image().unwrap().source;
    assert_eq!(source.path.as_deref(), Some(original.as_path()));
    assert_eq!(source.read().unwrap().as_ref(), png(64, 32).as_slice());

    key(&mut app, KeyCode::Char('o'));
    let opened = &app.chat.opened_links;
    assert!(
        opened.len() == 1 && opened[0].starts_with("image:"),
        "a copy opens in the system's viewer: {opened:?}"
    );
}

fn open_viewer_at_newest(app: &mut App) {
    let message = message_id(app, 0);
    assert!(app.open_gallery_at(GalleryOrigin::Sent {
        message,
        attachment: 0
    }));
}

#[test]
fn an_image_waiting_in_the_input_opens_at_its_place_after_the_chats() {
    let mut app = App::new();
    open_viewer(&mut app, 2, 0);
    key(&mut app, KeyCode::Esc);
    app.attach_image(&png(8, 8)).unwrap();
    app.attach_image(&png(9, 9)).unwrap();
    assert!(app.open_pending_image(2));
    assert_eq!(app.image_viewer_position(), Some((3, 4)), "[image 2]");
    assert_eq!(app.image_viewer_image().unwrap().name, "image-2.png");
    key(&mut app, KeyCode::Esc);
    assert!(!app.open_pending_image(7), "no such chip");
    assert_eq!(app.dialog(), None);
}
