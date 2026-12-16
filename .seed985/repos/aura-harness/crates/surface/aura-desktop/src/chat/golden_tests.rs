//! The native chat's look, pinned in pixel goldens (`crate::golden`),
//! recorded before batch 10 of the zui migration moved what paints it:
//! a reply with code, a quote, a table and a rule; a reply the user sent,
//! its quote on one line; a message with
//! attachments; the code's copy button just copied; a link and an image
//! under the pointer; a selection; steps' rows with a row's copy button
//! just copied; and the input with its caret.

use super::input::InputCanvas;
use super::select::Mark;
use super::tests::{hosted, CODE};
use super::*;
use crate::geom::{rgba, Point};
use crate::golden::{check_layers, Page};
use crate::grid::{Metrics, Palette};
use crate::scene::Layers;
use aura_core_types::attachments::AttachmentKind;
use aura_ui::events::AttachmentView;
use aura_ui_terminal::view::chat::{ChatFlash, Element, HostedChat, RowCopied};
use aura_ui_terminal::{App, Message, MessageRole, Theme};
use chrono::{DateTime, Local, TimeZone, Utc};
use ratatui::text::Line;
use std::sync::Arc;
use std::time::Instant;

/// Headers use the current local offset: fix their wall clock on every runner.
fn timestamp() -> DateTime<Utc> {
    Local::now()
        .offset()
        .with_ymd_and_hms(2026, 5, 28, 20, 26, 40)
        .earliest()
        .expect("a fixed local time")
        .with_timezone(&Utc)
}

/// `text` from `role`, sent at the header's fixed wall-clock time.
fn message(role: MessageRole, text: &str) -> Message {
    Message::new(role, text).with_timestamp(timestamp())
}

/// What a golden changes of the canvas.
#[derive(Default)]
struct Pointing {
    hovered_link: Option<(u64, usize)>,
    hovered_image: Option<(u64, usize)>,
    selection: Option<(Mark, Mark)>,
    /// The block a jump just landed on, flashed whole
    flash: Option<u64>,
    input: bool,
}

/// `view`, of `app`, painted on a fixed clock as `pointing` says,
/// against golden `name`.
fn golden(name: &str, app: &App, view: &HostedChat, pointing: &Pointing) {
    let (theme, metrics, now) = (Theme::by_name("cyber"), Metrics::new(14.0), Instant::now());
    let palette = Palette::from_theme(&theme);
    let mut view = view.clone();
    view.flash = (pointing.flash).map(|block| ChatFlash {
        block,
        started: now,
    });
    let input = (pointing.input)
        .then(|| app.hosted_input())
        .flatten()
        .map(|input| InputCanvas {
            input,
            thumbs: &[],
            clip: app.input_clip(),
            caret_on: true,
            composing: false,
        });
    let canvas = ChatCanvas {
        view: Some(&view),
        clip: app.chat_clip(),
        grid: GridCells::default(),
        colors: ChatColors::of(&theme, palette),
        slide: 0.0,
        selection: pointing.selection,
        hovered_link: pointing.hovered_link,
        hovered_plan: None,
        hovered_image: pointing.hovered_image,
        hovered_code: None,
        input,
        now,
        edge: None,
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let page = Page {
        width: (120.0 * metrics.cell.width).round() as u32,
        height: (40.0 * metrics.cell.height).round() as u32,
        background: rgba(palette.bg),
    };
    crate::text::with(|text| {
        let mut out = Layers::default();
        let mut painter = ChatPainter::default();
        painter.paint(
            &canvas,
            (text, metrics, palette),
            Point::new(0.0, 0.0),
            &mut out,
        );
        check_layers(name, page, &out, None, text);
    });
}

fn attachment(kind: AttachmentKind, name: &str) -> AttachmentView {
    AttachmentView {
        upload_id: None,
        kind,
        name: name.to_string(),
        media_type: "image/png".to_string(),
        bytes: 4096,
        label: 1,
        workspace_path: String::new(),
        local_path: None,
        preview: (kind == AttachmentKind::Image).then(|| Arc::from(vec![0_u8; 8])),
        state: aura_ui::events::UploadState::Stored,
    }
}

/// A reply with code, a quote, a table and a rule.
fn code_chat() -> App {
    let mut app = App::new();
    let reply = format!("{CODE}\n\n---\n\nThat is all.");
    app.add_message(message(MessageRole::Assistant, &reply));
    hosted(&mut app);
    app
}

/// A message with an image and a file, and a reply with a link.
fn attachments_chat() -> App {
    let mut app = App::new();
    let sent = message(MessageRole::User, "see [image 1] and [file 1]").with_attachments(vec![
        attachment(AttachmentKind::Image, "shot.png"),
        attachment(AttachmentKind::File, "notes.txt"),
    ]);
    app.add_message(sent);
    let reply = "Read [the docs](https://example.com/docs) first.";
    app.add_message(message(MessageRole::Assistant, reply));
    hosted(&mut app);
    app
}

fn view(app: &App) -> HostedChat {
    app.chat_view().expect("the chat is handed over").clone()
}

/// The id of the first block whose elements `has` holds.
fn block_with(view: &HostedChat, has: impl Fn(&[Element]) -> bool) -> u64 {
    (view.doc.blocks.iter())
        .find(|block| has(&block.elements))
        .map_or(0, |block| block.id)
}

#[test]
fn a_reply_with_code_a_quote_a_table_and_a_rule() {
    let app = code_chat();
    golden("chat-code", &app, &view(&app), &Pointing::default());
}

/// A reply the user sent to the agent's message, its quote folded to one
/// line over their words.
fn reply_chat() -> App {
    let mut app = App::new();
    let said = "The merge queue is green; shipping the fix now.\nSecond line.";
    app.add_message(message(MessageRole::Assistant, said));
    let quote = aura_ui::reply::ReplyTo::new("Agent", Some("2026-06-01 10:00 UTC".into()), said);
    app.add_message(message(
        MessageRole::User,
        &quote.wrap("Thanks, looks good."),
    ));
    hosted(&mut app);
    app
}

#[test]
fn a_reply_shows_its_quote_on_one_line() {
    let app = reply_chat();
    golden("chat-reply-quote", &app, &view(&app), &Pointing::default());
}

#[test]
fn a_message_with_attachments_and_a_reply() {
    let mut app = attachments_chat();
    let archive = AttachmentView {
        bytes: 133 * 1024,
        media_type: "application/zip".into(),
        ..attachment(AttachmentKind::File, "zero-payments-server-main.zip")
    };
    app.add_message(message(MessageRole::User, "[file 1]").with_attachments(vec![archive]));
    hosted(&mut app);
    golden("chat-attachments", &app, &view(&app), &Pointing::default());
}

#[test]
fn a_code_blocks_copy_button_just_copied() {
    let app = code_chat();
    let mut view = view(&app);
    let code = |elements: &[Element]| elements.iter().any(|e| matches!(e, Element::Code(_)));
    let block = block_with(&view, code);
    let element = (view.doc.blocks.iter().find(|b| b.id == block))
        .and_then(|b| {
            b.elements
                .iter()
                .position(|e| matches!(e, Element::Code(_)))
        })
        .unwrap_or(0);
    view.copied = Some((block, element));
    golden("chat-code-copied", &app, &view, &Pointing::default());
}

#[test]
fn a_link_and_an_image_under_the_pointer() {
    let app = attachments_chat();
    let view = view(&app);
    let link = (view.doc.blocks.iter())
        .find(|block| !block.links.is_empty())
        .map(|block| (block.id, 0));
    let image = view.doc.blocks.first().map(|block| (block.id, 0));
    let pointing = Pointing {
        hovered_link: link,
        hovered_image: image,
        ..Pointing::default()
    };
    golden("chat-hovered", &app, &view, &pointing);
}

#[test]
fn a_selection_across_the_chat_and_a_jumps_flash() {
    let app = code_chat();
    let view = view(&app);
    let block = view.doc.blocks.last().map_or(0, |block| block.id);
    let mark = |element, byte| Mark {
        block,
        element,
        part: 0,
        byte,
    };
    let pointing = Pointing {
        selection: Some((mark(0, 4), mark(1, 3))),
        flash: Some(block),
        ..Pointing::default()
    };
    golden("chat-selection", &app, &view, &pointing);
}

#[test]
fn steps_rows_with_a_row_copy_just_copied() {
    let mut app = App::new();
    app.add_message(message(MessageRole::User, "see this please"));
    let tool = aura_ui_terminal::Activity::tool("c1", "read_file", "{\"path\":\"a.rs\"}");
    let mut step = Message::activity(tool, false);
    step.update_activity(|activity| activity.finish("read"));
    app.add_message(step.with_timestamp(timestamp()));
    let reply = "Some words of prose.\n\n- read it\n\n```rust\nfn main() {}\n```";
    app.add_message(message(MessageRole::Assistant, reply));
    hosted(&mut app);
    let mut view = view(&app);
    if let Some(block) = view
        .doc
        .blocks
        .iter()
        .find(|block| !block.copies.is_empty())
    {
        view.copied_row = Some(RowCopied {
            block: block.id,
            index: 0,
            button: Line::from("\u{2713} Copied"),
        });
    }
    golden("chat-steps", &app, &view, &Pointing::default());
}

#[test]
fn the_input_with_text_and_its_caret() {
    let mut app = code_chat();
    app.handle_paste("a draft to send");
    hosted(&mut app);
    let pointing = Pointing {
        input: true,
        ..Pointing::default()
    };
    golden("chat-input", &app, &view(&app), &pointing);
}
