//! The chat painted natively (`AURA_DESKTOP_NATIVE_CHAT`), with a sent
//! message carrying an image and a file.

use super::fixtures::seed;
use super::support::snapshot;
use crate::shell::tests::stage;
use aura_core_types::attachments::AttachmentKind;
use aura_ui::events::{AttachmentView, MessageData, MessageRole, UiCommand};
use std::sync::Arc;

fn attachment(kind: AttachmentKind, name: &str, label: usize) -> AttachmentView {
    AttachmentView {
        upload_id: None,
        kind,
        name: name.to_string(),
        media_type: "image/png".to_string(),
        bytes: 120_000,
        label,
        workspace_path: String::new(),
        local_path: None,
        preview: (kind == AttachmentKind::Image).then(png),
        state: aura_ui::events::UploadState::Stored,
    }
}

/// A small picture, so the snapshot shows a real thumbnail.
fn png() -> Arc<[u8]> {
    let image = image::RgbaImage::from_fn(64, 48, |x, y| {
        let shade = u8::try_from((x * 4) % 256).unwrap_or(0);
        image::Rgba([shade, 120, u8::try_from(y * 5).unwrap_or(0), 255])
    });
    let mut bytes = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("encode");
    Arc::from(bytes.into_inner())
}

#[test]
fn the_native_chat_paints_messages_code_and_attachments() {
    let mut h = stage();
    seed(&mut h);
    h.shell.tabs.front_mut().tui.set_host_chat(true);
    let mut sent = MessageData::new(MessageRole::User, "What is in [image 1] and [file 1]?");
    sent.attachments = vec![
        attachment(AttachmentKind::Image, "screen.png", 1),
        attachment(AttachmentKind::File, "report.pdf", 1),
    ];
    let reply = MessageData::new(
        MessageRole::Assistant,
        "The screenshot shows the **build** passing.\n\n- `cargo test` ran 1,902 tests\n- \
         the report lists [three issues](https://example.com/issues)\n\n```rust\nfn main() {\n    \
         println!(\"hello\");\n}\n```\n\n| file | lines |\n|---|--:|\n| a.rs | 12 |",
    );
    h.apply([UiCommand::LoadConversation(vec![sent, reply])]);
    let text = h.screen();
    assert!(
        !text.contains("The screenshot shows"),
        "the grid leaves it blank: {text}"
    );
    let view = h.shell.tabs.front().tui.chat_view().expect("handed over");
    assert_eq!(view.doc.blocks.len(), 2);
    for _ in 0..500 {
        if !h.shell.painter.chat().waiting() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
        h.shell.dirty = true;
        h.shell.frame(h.now);
    }
    h.shell.dirty = true;
    snapshot("native_chat", &mut h);
}

#[test]
fn the_native_input_paints_its_text_chips_and_strip() {
    let mut h = stage();
    seed(&mut h);
    h.shell.tabs.front_mut().tui.set_host_chat(true);
    let image = image::RgbaImage::from_pixel(40, 30, image::Rgba([10, 120, 200, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let tui = &mut h.shell.tabs.front_mut().tui;
    tui.attach_image(png.get_ref()).unwrap();
    h.type_text("what is in this picture?");
    h.apply([]);
    let input = h
        .shell
        .tabs
        .front()
        .tui
        .hosted_input()
        .expect("handed over");
    assert!(input.rows[0].text().starts_with("[image 1]"));
    assert!(!h.screen().contains("what is in this"), "not in the cells");
    snapshot("native_input", &mut h);
}
