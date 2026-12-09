use super::hits::SpotKind;
use super::*;
use crate::geom::Point;
use crate::grid::{Metrics, Palette};
use crate::scene::{Layers, Quad};
use crate::text::TextSystem;
use aura_core_types::attachments::AttachmentKind;
use aura_ui::events::{AttachmentView, UiCommand};
use aura_ui_terminal::design::{ICON_COLUMNS, ICON_GAP};
use aura_ui_terminal::{App, Message, MessageRole, Theme};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use std::sync::Arc;

pub(super) const CODE: &str = "Here is **the** plan:\n\n- read `main.rs`\n- [x] test it\n\n> a quote\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn main() {}\n```";

/// `app` drawn with the chat hosted, 120 by 40 cells.
pub(super) fn hosted(app: &mut App) {
    hosted_at(app, (120, 40));
}

/// `app` drawn with the chat hosted, `width` by `height` cells.
pub(super) fn hosted_at(app: &mut App, (width, height): (u16, u16)) {
    app.set_host_chat(true);
    let theme = Theme::by_name("cyber");
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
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
    paint_hovering(app, painter, (text, None))
}

/// [`paint_with`] with the pointer on link `hovered`, by block and index.
pub(super) fn paint_hovering(
    app: &App,
    painter: &mut ChatPainter,
    (text, hovered): (&mut TextSystem, Option<(u64, usize)>),
) -> (Layers, [i32; 4]) {
    paint_frame(app, painter, (text, hovered, std::time::Instant::now()))
}

/// [`paint_with`] as a frame drawn at `now`, a pinned instant.
pub(super) fn paint_at(
    app: &App,
    painter: &mut ChatPainter,
    (text, now): (&mut TextSystem, std::time::Instant),
) -> (Layers, [i32; 4]) {
    paint_frame(app, painter, (text, None, now))
}

/// [`paint_hovering`] as a frame drawn at `now`.
fn paint_frame(
    app: &App,
    painter: &mut ChatPainter,
    (text, hovered, now): (&mut TextSystem, Option<(u64, usize)>, std::time::Instant),
) -> (Layers, [i32; 4]) {
    let theme = Theme::by_name("cyber");
    let palette = Palette::from_theme(&theme);
    let metrics = Metrics::new(14.0);
    let view = app.chat_view().expect("the chat is handed over");
    let canvas = ChatCanvas {
        view: Some(view),
        clip: app.chat_clip(),
        grid: crate::chat::GridCells::default(),
        colors: ChatColors::of(&theme, palette),
        slide: 0.0,
        selection: None,
        hovered_link: hovered,
        hovered_plan: None,
        hovered_image: None,
        hovered_code: None,
        input: None,
        now,
        edge: None,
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
    // Tall enough that both messages are on screen.
    hosted_at(&mut app, (120, 60));
    let mut painter = ChatPainter::default();
    let (out, body) = paint(&app, &mut painter);
    assert_eq!(painter.laid(), 2);
    assert!(out.over.len() > 40, "glyphs: {}", out.over.len());
    let rounded = out.under.iter().filter(|quad| quad.radius > 0).count();
    // The avatar's two quads, the file card, inline code and the code
    // box; an image has no fill, only its border.
    assert!(rounded >= 4, "rounded quads: {rounded}");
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
    // Following, the blocks up from the end that fill the body alone.
    let laid = painter.laid();
    assert!(laid > 3 && laid < 40, "laid {laid}");

    app.scroll_up(30);
    hosted(&mut app);
    let (out, body) = paint(&app, &mut painter);
    // Only the blocks scrolled in: those on screen before are kept.
    let laid = painter.laid();
    assert!(laid > 0 && laid < 40, "laid {laid}");
    assert!(!out.over.is_empty());
    assert!(out.over.iter().all(|quad| inside(quad, body)));
}

#[test]
fn the_agents_text_keeps_to_the_grids_column() {
    let words = ["a reply long enough to wrap"; 30].join(" ");
    for width in [120, 70] {
        let mut app = App::new();
        app.add_message(Message::new(MessageRole::Assistant, &words));
        hosted_at(&mut app, (width, 40));
        let (out, _) = paint(&app, &mut ChatPainter::default());
        let view = app.chat_view().unwrap();
        let cell = Metrics::new(14.0).cell;
        #[allow(clippy::cast_possible_truncation)]
        let edge = |cells: u16| (f32::from(cells) * cell.width).round() as i32;
        let (left, right) = (edge(view.text.x), edge(view.text.right()));
        assert!(view.text.x > view.body.x, "side padding at {width}");
        // The avatar's initial sits in the gutter, left of the column.
        let (avatar, glyphs): (Vec<&Quad>, Vec<&Quad>) =
            (out.over.iter().filter(|quad| quad.w > 0)).partition(|quad| quad.x < left);
        let gutter = edge(view.text.x) - edge(view.text.x - view.gutter);
        assert!(avatar.iter().all(|quad| quad.x >= left - gutter));
        let glyphs = glyphs.into_iter();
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
        view: Some(app.chat_view().unwrap()),
        clip: app.chat_clip(),
        grid: crate::chat::GridCells::default(),
        colors,
        slide: 0.0,
        selection: None,
        hovered_link: None,
        hovered_plan: None,
        hovered_image: None,
        hovered_code: None,
        input: None,
        now: std::time::Instant::now(),
        edge: None,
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
    // The whole reply at once, and the user's block when it shows.
    assert!(
        whole.elements_laid() >= elements,
        "{}",
        whole.elements_laid()
    );
    assert_eq!(streamed, at_once);
    let spots = |painter: &ChatPainter| format!("{:?}", painter.painted_spots());
    assert_eq!(spots(&painter), spots(&whole));
}

/// A code box's shade goes under its own element, not the whole block:
/// put first in the block, it moved the quads of the elements before
/// it, and the next revision kept the box and lost an inline code shade.
#[test]
fn a_streaming_reply_with_code_paints_each_frame_as_a_fresh_painter_would() {
    let mut app = App::new();
    app.add_message(Message::new(MessageRole::User, "go"));
    app.process_command(UiCommand::StartStreaming);
    let reply = "Then `cargo test` runs.\n\n```rust\nfn main() {}\n```\n\n".repeat(3);
    let (mut text, mut painter) = (TextSystem::new(), ChatPainter::default());
    for (i, chunk) in reply.as_bytes().chunks(9).enumerate() {
        let chunk = std::str::from_utf8(chunk).unwrap();
        app.process_command(UiCommand::AppendText(chunk.to_string()));
        hosted(&mut app);
        let (streamed, _) = paint_with(&app, &mut painter, &mut text);
        let (fresh, _) = paint_with(&app, &mut ChatPainter::default(), &mut text);
        assert!(streamed == fresh, "chunk {i} differs from a fresh paint");
    }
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

/// The grid's column of `needle`'s first character in `app` drawn as
/// cells, 120 by 40, the chat not hosted.
fn grid_column(app: &mut App, needle: &str) -> u16 {
    app.set_host_chat(false);
    let theme = Theme::by_name("cyber");
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal
        .draw(|frame| aura_ui_terminal::render(frame, app, &theme))
        .unwrap();
    let buffer = terminal.backend().buffer();
    let width = buffer.area.width;
    let found = (0..buffer.area.height).find_map(|y| {
        let row: Vec<&str> = (0..width).map(|x| buffer[(x, y)].symbol()).collect();
        let text: String = row.concat();
        let at = text.find(needle)?;
        Some(u16::try_from(text[..at].chars().count()).unwrap())
    });
    found.unwrap_or_else(|| panic!("{needle:?} not drawn"))
}

/// A message sent, a step and a reply with prose, a list and code.
pub(super) fn exchange_with_content() -> App {
    let mut app = App::new();
    app.add_message(Message::new(MessageRole::User, "see this please"));
    let tool = aura_ui_terminal::Activity::tool("c1", "read_file", "{\"path\":\"a.rs\"}");
    let mut step = Message::activity(tool, false);
    step.update_activity(|activity| activity.finish("read"));
    app.add_message(step);
    let reply = "Some words of prose.\n\n- read it\n\n```rust\nfn main() {}\n```";
    app.add_message(Message::new(MessageRole::Assistant, reply));
    app
}

#[test]
fn the_text_and_its_content_sit_where_the_grid_put_them() {
    let mut app = exchange_with_content();
    let grid = [
        grid_column(&mut app, "see this"),
        grid_column(&mut app, "Read a.rs"),
        grid_column(&mut app, "Some words"),
        grid_column(&mut app, "fn main"),
        grid_column(&mut app, "\u{256d}\u{2500} Rust"),
    ];
    hosted(&mut app);
    let mut painter = ChatPainter::default();
    paint(&app, &mut painter);
    let view = app.chat_view().unwrap();
    let cell = Metrics::new(14.0).cell.width;
    // The grid's chat keeps the same gutter for its avatars.
    let x = |column: u16| f32::from(column) * cell;
    let spots = painter.painted_spots();
    let left_of = |block: usize, want: &dyn Fn(&SpotKind) -> bool| {
        let (_, spots) = spots[block];
        spots
            .iter()
            .find(|spot| want(&spot.kind))
            .expect("painted")
            .rect[0]
    };
    let text = |element| move |kind: &SpotKind| matches!(kind, SpotKind::Text { element: e, .. } if *e == element);
    // The user's text under its header (no prompt), the step's name
    // after its arrow, the blank past it and its mark (the arrow on the
    // text's edge), prose, code.
    let steps = left_of(1, &|kind| matches!(kind, SpotKind::Cells { .. }));
    let label = u16::try_from(ICON_COLUMNS + ICON_GAP).unwrap();
    let placed = [
        left_of(0, &text(1)),
        steps + cell * (f32::from(label) + 2.0),
        left_of(2, &text(0)),
        left_of(2, &text(3)),
    ];
    for (native, column) in placed.iter().zip(grid) {
        assert!(
            (native - x(column)).abs() < 1.0,
            "{native} for column {column}"
        );
    }
    assert_eq!(view.text.x, grid[4], "the code box starts on the column");
}
