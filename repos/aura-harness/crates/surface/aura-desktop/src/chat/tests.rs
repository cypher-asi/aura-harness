use super::*;
use crate::geom::Point;
use crate::grid::{Metrics, Palette};
use crate::scene::{Layers, Quad};
use crate::text::TextSystem;
use aura_core_types::attachments::AttachmentKind;
use aura_ui::events::AttachmentView;
use aura_ui_terminal::{App, Message, MessageRole, Theme};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use std::sync::Arc;

pub(super) const CODE: &str = "Here is **the** plan:\n\n- read `main.rs`\n- [x] test it\n\n> a quote\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn main() {}\n```";

/// `app` drawn with the chat hosted, 120 by 40 cells.
pub(super) fn hosted(app: &mut App) {
    app.set_host_chat(true);
    let theme = Theme::by_name("cyber");
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal
        .draw(|frame| aura_ui_terminal::render(frame, app, &theme))
        .unwrap();
}

fn attachment(kind: AttachmentKind, name: &str, label: usize) -> AttachmentView {
    AttachmentView {
        upload_id: None,
        kind,
        name: name.to_string(),
        media_type: "image/png".to_string(),
        bytes: 4096,
        label,
        workspace_path: String::new(),
        local_path: None,
        preview: (kind == AttachmentKind::Image).then(|| Arc::from(vec![0_u8; 8])),
        state: aura_ui::events::UploadState::Stored,
    }
}

/// The chat of `app` painted, and the body's pixels.
pub(super) fn paint(app: &App, painter: &mut ChatPainter) -> (Layers, [i32; 4]) {
    let theme = Theme::by_name("cyber");
    let palette = Palette::from_theme(&theme);
    let metrics = Metrics::new(14.0);
    let view = app.chat_view().expect("the chat is handed over");
    let canvas = ChatCanvas {
        view,
        clip: app.chat_clip(),
        colors: ChatColors::of(&theme, palette),
        slide: 0.0,
        selection: None,
        input: None,
        now: std::time::Instant::now(),
    };
    let mut text = TextSystem::new();
    let mut out = Layers::default();
    let origin = Point::new(0.0, 0.0);
    painter.paint(&canvas, (&mut text, metrics, palette), origin, &mut out);
    let cell = metrics.cell;
    #[allow(clippy::cast_possible_truncation)]
    let edge = |cells: u16, size: f32| (f32::from(cells) * size).round() as i32;
    let body = view.body;
    let rect = [
        edge(body.x, cell.width),
        edge(body.y, cell.height),
        edge(body.right(), cell.width),
        edge(body.bottom(), cell.height),
    ];
    (out, rect)
}

fn inside(quad: &Quad, [left, top, right, bottom]: [i32; 4]) -> bool {
    let (w, h) = (
        i32::try_from(quad.w).unwrap(),
        i32::try_from(quad.h).unwrap(),
    );
    quad.x >= left && quad.y >= top && quad.x + w <= right && quad.y + h <= bottom
}

#[test]
fn a_hosted_chat_paints_its_text_boxes_and_attachments_inside_the_body() {
    let mut app = App::new();
    let sent =
        Message::new(MessageRole::User, "see [image 1] and [file 1]").with_attachments(vec![
            attachment(AttachmentKind::Image, "shot.png", 1),
            attachment(AttachmentKind::File, "notes.txt", 1),
        ]);
    app.add_message(sent);
    app.add_message(Message::new(MessageRole::Assistant, CODE));
    hosted(&mut app);
    let mut painter = ChatPainter::default();
    let (out, body) = paint(&app, &mut painter);
    assert_eq!(painter.laid(), 2);
    assert!(out.over.len() > 40, "glyphs: {}", out.over.len());
    let rounded = out.under.iter().filter(|quad| quad.radius > 0).count();
    // The user's band, the image placeholder, the file card, inline code
    // and the code box.
    assert!(rounded >= 5, "rounded quads: {rounded}");
    assert!(out
        .under
        .iter()
        .chain(&out.over)
        .all(|quad| inside(quad, body)));

    let (again, _) = paint(&app, &mut painter);
    assert_eq!(painter.laid(), 0, "kept blocks are not painted again");
    assert_eq!(again.over.len(), out.over.len());
}

#[test]
fn a_long_chat_paints_only_the_blocks_on_screen() {
    let mut app = App::new();
    for i in 0..2000 {
        let role = if i % 2 == 0 {
            MessageRole::User
        } else {
            MessageRole::Assistant
        };
        app.add_message(Message::new(
            role,
            &format!("message {i} with a few words in it"),
        ));
    }
    hosted(&mut app);
    let mut painter = ChatPainter::default();
    let (out, body) = paint(&app, &mut painter);
    assert!(
        painter.laid() > 3 && painter.laid() < 40,
        "laid {}",
        painter.laid()
    );
    assert!(!out.over.is_empty());
    assert!(out.over.iter().all(|quad| inside(quad, body)));
}

#[test]
fn steps_keep_their_cells_through_the_grid_brush() {
    let mut app = App::new();
    let mut step = Message::activity(
        aura_ui_terminal::Activity::tool("c1", "read_file", "{\"path\":\"a.rs\"}"),
        false,
    );
    step.update_activity(|activity| activity.finish("read"));
    app.add_message(Message::new(MessageRole::User, "read it"));
    app.add_message(step);
    hosted(&mut app);
    let view = app.chat_view().unwrap();
    assert!(view
        .doc
        .blocks
        .iter()
        .any(|block| block.role == aura_ui_terminal::view::chat::BlockRole::Rows));
    let (out, _) = paint(&app, &mut ChatPainter::default());
    assert!(!out.over.is_empty());
}

#[test]
fn a_theme_switched_while_running_repaints_the_text_in_its_colors() {
    let mut app = App::new();
    app.add_message(Message::new(MessageRole::Assistant, "plain words"));
    hosted(&mut app);
    let mut painter = ChatPainter::default();
    paint(&app, &mut painter);
    let day = Theme::by_name("minimal");
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal
        .draw(|frame| aura_ui_terminal::render(frame, &mut app, &day))
        .unwrap();
    let palette = Palette::from_theme(&day);
    let colors = ChatColors::of(&day, palette);
    let canvas = ChatCanvas {
        view: app.chat_view().unwrap(),
        clip: app.chat_clip(),
        colors,
        slide: 0.0,
        selection: None,
        input: None,
        now: std::time::Instant::now(),
    };
    let mut out = Layers::default();
    let mut text = TextSystem::new();
    let style = (&mut text, Metrics::new(14.0), palette);
    painter.paint(&canvas, style, Point::new(0.0, 0.0), &mut out);
    let reply = ChatColors::term(Some(day.colors.text), colors.text);
    assert!(
        out.over.iter().any(|quad| quad.color == reply),
        "the new theme's text color"
    );
}

#[test]
fn a_running_console_is_painted_again_as_its_clock_moves() {
    use aura_ui::events::{BootUpdate, UiCommand};
    let boot = |update| UiCommand::Boot {
        id: "boot-1".to_string(),
        update,
    };
    let mut app = App::new();
    app.process_command(boot(BootUpdate::Begin {
        title: "Moving to the cloud".into(),
    }));
    hosted(&mut app);
    let mut painter = ChatPainter::default();
    paint(&app, &mut painter);
    assert_eq!(painter.laid(), 1);

    let repainted = (0..1000).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(2));
        hosted(&mut app);
        paint(&app, &mut painter);
        painter.laid() == 1
    });
    assert!(repainted, "painted again as its clock moves");

    app.process_command(boot(BootUpdate::End {
        ok: true,
        summary: "Now running in the cloud.".into(),
    }));
    hosted(&mut app);
    paint(&app, &mut painter);
    std::thread::sleep(std::time::Duration::from_millis(5));
    hosted(&mut app);
    paint(&app, &mut painter);
    assert_eq!(painter.laid(), 0, "an ended console is kept");
}
