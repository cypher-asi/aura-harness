use super::*;
use crate::geom::Point;
use crate::grid::{Metrics, Palette};
use crate::scene::{Layers, Quad};
use crate::text::TextSystem;
use aura_core_types::attachments::AttachmentKind;
use aura_ui::events::{AttachmentView, UiCommand};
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
    paint_with(app, painter, &mut TextSystem::new())
}

/// [`paint`] with the fonts and atlas of `text`.
fn paint_with(app: &App, painter: &mut ChatPainter, text: &mut TextSystem) -> (Layers, [i32; 4]) {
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
    let mut out = Layers::default();
    let origin = Point::new(0.0, 0.0);
    painter.paint(&canvas, (text, metrics, palette), origin, &mut out);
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
fn a_streaming_reply_paints_only_its_open_end_and_as_painting_it_whole_would() {
    let mut app = App::new();
    app.add_message(Message::new(MessageRole::User, "go"));
    hosted(&mut app);
    app.process_command(UiCommand::StartStreaming);
    let reply: String = (0..60)
        .map(|line| format!("Paragraph {line} says what step {line} found.\n\n"))
        .collect();
    let (mut text, mut painter) = (TextSystem::new(), ChatPainter::default());
    let mut anew = Vec::new();
    for chunk in reply.as_bytes().chunks(30) {
        let chunk = std::str::from_utf8(chunk).unwrap();
        app.process_command(UiCommand::AppendText(chunk.to_string()));
        hosted(&mut app);
        paint_with(&app, &mut painter, &mut text);
        anew.push(painter.elements_laid());
    }
    let elements = app
        .chat_view()
        .unwrap()
        .doc
        .blocks
        .last()
        .unwrap()
        .elements
        .len();
    assert!(elements > 60, "{elements} elements");
    // The open paragraph, and the ones a chunk settled or started.
    assert!(anew.iter().all(|anew| *anew <= 4), "painted anew: {anew:?}");

    let (streamed, _) = paint_with(&app, &mut painter, &mut text);
    let mut whole = ChatPainter::default();
    let (at_once, _) = paint_with(&app, &mut whole, &mut text);
    // The user's block is above the screen.
    assert_eq!(whole.elements_laid(), elements, "the whole reply at once");
    assert_eq!(streamed, at_once);
    let spots = |painter: &ChatPainter| format!("{:?}", painter.painted_spots());
    assert_eq!(spots(&painter), spots(&whole));
}

/// A block of `n` elements, each 10 pixels tall with one quad under its
/// text and one over, a band before them when `band` is set.
fn ten_pixel_elements(n: usize, band: bool) -> block::Painted {
    let mut painted = block::Painted::default();
    let quad = |y: f32| Quad::solid(0.0, y, 10.0, y + 10.0, [255; 4]).unwrap();
    for element in 0..=n {
        #[allow(clippy::cast_precision_loss)]
        let y = element as f32 * 10.0;
        painted.starts.push(block::ElementStart {
            under: painted.layers.under.len(),
            over: painted.layers.over.len(),
            spots: 0,
            y,
        });
        if element < n {
            painted.layers.under.push(quad(y));
            painted.layers.over.push(quad(y));
        }
    }
    if band {
        painted.layers.under.insert(0, quad(0.0));
    }
    painted
}

#[test]
fn a_block_draws_only_the_elements_on_screen_and_one_either_side() {
    let mut out = Layers::default();
    // The block's top at 100, the body from 140 to 160: elements 4 and 5.
    ten_pixel_elements(10, false).lowered_into(100, (140.0, 160.0), &mut out);
    let tops = |quads: &[Quad]| quads.iter().map(|quad| quad.y).collect::<Vec<_>>();
    assert_eq!(tops(&out.under), [130, 140, 150, 160]);
    assert_eq!(tops(&out.over), [130, 140, 150, 160]);

    let mut out = Layers::default();
    ten_pixel_elements(10, true).lowered_into(100, (140.0, 160.0), &mut out);
    assert_eq!(out.under.len(), 11, "with a band, the whole block");
}
