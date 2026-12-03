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
    hosted_at(app, 120);
}

/// `app` drawn with the chat hosted, `width` by 40 cells.
fn hosted_at(app: &mut App, width: u16) {
    app.set_host_chat(true);
    let theme = Theme::by_name("cyber");
    let mut terminal = Terminal::new(TestBackend::new(width, 40)).unwrap();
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
    paint(&app, &mut painter);
    // Following, the last message sent heads the view, its reply below.
    assert_eq!(painter.laid(), 2, "the last exchange alone");

    app.scroll_up(30);
    hosted(&mut app);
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
fn the_agents_text_keeps_to_the_grids_column() {
    let words = ["a reply long enough to wrap"; 30].join(" ");
    for width in [120, 70] {
        let mut app = App::new();
        app.add_message(Message::new(MessageRole::Assistant, &words));
        hosted_at(&mut app, width);
        let (out, _) = paint(&app, &mut ChatPainter::default());
        let view = app.chat_view().unwrap();
        let cell = Metrics::new(14.0).cell;
        #[allow(clippy::cast_possible_truncation)]
        let edge = |cells: u16| (f32::from(cells) * cell.width).round() as i32;
        let (left, right) = (edge(view.text.x), edge(view.text.right()));
        assert!(view.text.x > view.body.x, "side padding at {width}");
        let glyphs = out.over.iter().filter(|quad| quad.w > 0);
        let x0 = glyphs.clone().map(|quad| quad.x).min().unwrap();
        let x1 = glyphs
            .map(|quad| quad.x + i32::try_from(quad.w).unwrap())
            .max()
            .unwrap();
        assert!(
            x0 >= left && x0 < left + edge(1),
            "{x0} from {left} at {width}"
        );
        assert!(x1 <= right, "{x1} past {right} at {width}");
        assert!(
            x1 > right - edge(8),
            "wraps near the column's end: {x1} {right}"
        );
    }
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
