use super::*;
use crate::components::{Message, MessageRole};
use crate::events::{AttachmentKind, AttachmentView};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use std::sync::Arc;

pub(super) fn chat() -> App {
    let mut app = App::new();
    app.add_message(Message::new(MessageRole::User, "hello there"));
    let reply =
        "see [docs](https://docs.dev) and [local](file:///etc/passwd)\n\n```sh\nls -la\n```";
    app.add_message(Message::new(MessageRole::Assistant, reply));
    app
}

pub(super) fn draw(app: &mut App) -> Buffer {
    let theme = Theme::by_name("cyber");
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, app, &theme))
        .unwrap();
    terminal.backend().buffer().clone()
}

pub(super) fn text_of(buffer: &Buffer) -> String {
    let area = buffer.area;
    (area.top()..area.bottom())
        .map(|y| {
            (area.left()..area.right())
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn in_any(rects: &[Rect], (x, y): (u16, u16)) -> bool {
    rects
        .iter()
        .any(|rect| x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom())
}

#[test]
fn with_the_switch_off_the_grid_draws_the_chat_and_nothing_is_handed_over() {
    let mut app = chat();
    let screen = text_of(&draw(&mut app));
    assert!(screen.contains("hello there"));
    assert!(app.chat_view().is_none());
    assert!(app.chat_clip().is_empty());
}

#[test]
fn with_the_switch_on_the_body_is_blank_and_the_doc_is_published() {
    let mut app = chat();
    app.set_host_chat(true);
    let buffer = draw(&mut app);
    assert!(!text_of(&buffer).contains("hello there"));
    let view = app.chat_view().expect("handed over");
    assert_eq!(view.doc.blocks.len(), 2);
    assert!(view.following);
    assert_eq!(
        view.anchor.map(|anchor| anchor.block),
        Some(view.doc.blocks[0].id)
    );
    assert!(view.input.is_some(), "the input box stays the grid's");
    assert!(!app.chat_clip().is_empty());
    for rect in app.chat_clip() {
        for y in rect.top()..rect.bottom() {
            for x in rect.left()..rect.right() {
                assert_eq!(buffer[(x, y)].symbol(), " ", "({x}, {y}) is blank");
            }
        }
    }
    assert!(
        app.prose_rows().is_empty(),
        "no prose is set over the blank body"
    );
}

#[test]
fn the_hosted_chat_still_scrolls_by_pixels_under_a_popup() {
    let mut app = chat();
    app.set_host_chat(true);
    app.set_smooth_scroll(true);
    draw(&mut app);
    let body = app.chat_view().expect("handed over").body;
    let view = app.chat_scroll().expect("blanking the body covers nothing");
    assert_eq!(view.body, body);
    app.handle_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
    draw(&mut app);
    assert!(
        app.overlay().areas().any(|area| area.intersects(body)),
        "the slash menu is over the body"
    );
    // A layer over the chat: the chat under it slides on as it was.
    assert_eq!(app.chat_scroll(), Some(view));
}

#[test]
fn a_popup_over_the_hosted_body_stays_in_its_clip_under_the_overlay() {
    let mut app = chat();
    app.set_host_chat(true);
    app.handle_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
    let buffer = draw(&mut app);
    let body = app.chat_view().expect("handed over").body;
    let covered: Vec<(u16, u16)> = (body.top()..body.bottom())
        .flat_map(|y| (body.left()..body.right()).map(move |x| (x, y)))
        .filter(|at| buffer[*at].symbol() != " ")
        .collect();
    assert!(!covered.is_empty(), "the slash menu is over the body");
    // The chat is painted under it, and the menu over the chat.
    assert!(covered.iter().all(|at| in_any(app.chat_clip(), *at)));
    assert!(covered.iter().all(|&(x, y)| app.overlay().covers(x, y)));
}

#[test]
fn actions_open_only_safe_links_and_copy_code() {
    let mut app = chat();
    app.set_host_chat(true);
    draw(&mut app);
    let reply = Arc::clone(&app.chat_view().unwrap().doc.blocks[1]);
    let link = |url: &str| reply.links.iter().position(|l| l.as_ref() == url).unwrap();
    assert!(app.chat_action(ChatAction::OpenLink {
        block: reply.id,
        link: link("https://docs.dev"),
    }));
    assert!(app.chat_action(ChatAction::OpenLink {
        block: reply.id,
        link: link("aura-file:/etc/passwd"),
    }));
    assert!(app.detail_view().is_none());
    assert!(
        reply.links.iter().all(|url| !url.starts_with("file:")),
        "file URIs must never reach the system opener"
    );
    assert!(!app.chat_action(ChatAction::OpenLink {
        block: reply.id,
        link: reply.links.len(),
    }));
    assert_eq!(app.chat.opened_links, ["https://docs.dev"]);
    let code = reply
        .elements
        .iter()
        .position(|element| matches!(element, Element::Code(_)))
        .unwrap();
    assert!(app.chat_action(ChatAction::CopyCode {
        block: reply.id,
        element: code,
    }));
    assert_eq!(app.select.copy_pending_text.as_deref(), Some("ls -la"));
    assert!(!app.chat_action(ChatAction::OpenLink {
        block: 999_999,
        link: 0
    }));
}

#[test]
fn a_url_in_a_warning_opens_alone_or_after_another_notice() {
    use crate::events::UiCommand;
    const URL: &str = "https://example.com/limits";
    for before in [None, Some(UiCommand::ShowSuccess("saved".to_string()))] {
        let mut app = App::new();
        app.set_host_chat(true);
        let warning = UiCommand::ShowWarning(format!("rate limited, see {URL}."));
        for command in before.into_iter().chain([warning]) {
            app.process_command(command);
        }
        draw(&mut app);
        let block = Arc::clone(app.chat_view().unwrap().doc.blocks.last().unwrap());
        let link = block
            .links
            .iter()
            .position(|url| url.as_ref() == URL)
            .expect("the warning's address is a link");
        assert!(app.chat_action(ChatAction::OpenLink {
            block: block.id,
            link
        }));
        assert_eq!(app.chat.opened_links, [URL], "the full stop left out");
    }
}

#[test]
fn opening_an_attachment_shows_a_file_in_its_folder_and_never_runs_it() {
    let mut app = App::new();
    let file = AttachmentView {
        upload_id: None,
        kind: AttachmentKind::File,
        name: "run.sh".to_string(),
        media_type: "text/x-sh".to_string(),
        bytes: 10,
        label: 1,
        workspace_path: String::new(),
        local_path: Some(std::path::PathBuf::from("/tmp/uploads/run.sh")),
        preview: None,
        state: aura_ui::events::UploadState::Stored,
    };
    let message = Message::new(MessageRole::User, "[file 1]").with_attachments(vec![file]);
    app.add_message(message);
    app.set_host_chat(true);
    draw(&mut app);
    let block = app.chat_view().unwrap().doc.blocks[0].id;
    assert!(app.chat_action(ChatAction::OpenAttachment { block, index: 0 }));
    assert_eq!(app.chat.opened_links, ["folder:/tmp/uploads"]);
    assert!(!app.chat_action(ChatAction::OpenAttachment { block, index: 1 }));
}

#[test]
fn scroll_requests_move_the_chat() {
    let mut app = App::new();
    for i in 0..60 {
        app.add_message(Message::new(MessageRole::Assistant, &format!("reply {i}")));
    }
    app.set_host_chat(true);
    draw(&mut app);
    app.chat_action(ChatAction::Scroll(ChatScrollRequest::PageUp));
    draw(&mut app);
    assert!(!app.chat_view().unwrap().following);
    app.chat_action(ChatAction::Scroll(ChatScrollRequest::Bottom));
    draw(&mut app);
    assert!(app.chat_view().unwrap().following);
    app.chat_action(ChatAction::Scroll(ChatScrollRequest::Top));
    draw(&mut app);
    let view = app.chat_view().unwrap();
    assert_eq!(
        view.anchor.map(|anchor| anchor.block),
        Some(view.doc.blocks[0].id)
    );
}

#[test]
fn the_anchor_says_how_far_into_its_block_the_top_is_and_a_jump_lights_its_block() {
    let mut app = App::new();
    // On a held clock: the jump lands at the last frame's time, and the
    // next frame draws its flash however long the machine takes.
    app.hold_frame_time();
    for i in 0..60 {
        let text = format!("reply {i}\n\nwith a second paragraph\n\nand a third");
        app.add_message(Message::new(MessageRole::Assistant, &text));
    }
    app.set_host_chat(true);
    draw(&mut app);
    app.chat_action(ChatAction::Scroll(ChatScrollRequest::PageUp));
    draw(&mut app);
    let anchor = app.chat_view().unwrap().anchor.expect("scrolled up");
    assert!(anchor.of > 1, "{anchor:?}");
    assert!(anchor.rows < anchor.of, "{anchor:?}");
    assert!((0.0..1.0).contains(&anchor.share()));

    let block = app.chat_view().unwrap().doc.blocks[3].id;
    app.land_chat_jump(block, 0, (100, 20));
    draw(&mut app);
    assert_eq!(
        app.chat_view().unwrap().flash.map(|flash| flash.block),
        Some(block)
    );
}

#[test]
fn the_handed_over_column_leaves_a_gutter_for_the_avatars() {
    let mut app = chat();
    draw(&mut app);
    let grid = app.areas.chat_text.expect("the grid's column");
    app.set_host_chat(true);
    draw(&mut app);
    let view = app.chat_view().expect("handed over");
    let gutter = crate::view::chat::AVATAR_GUTTER;
    assert_eq!(view.gutter, gutter);
    // The grid's chat keeps the same gutter for its avatars, so
    // both lay the rows out in one column.
    assert_eq!(view.text, grid);
    assert_eq!(app.areas.chat_text, Some(view.text), "rows laid out there");
}
