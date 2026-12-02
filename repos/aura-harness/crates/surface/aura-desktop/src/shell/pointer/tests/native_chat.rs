use super::*;
use crate::chat::hits::ChatHit;
use aura_core_types::attachments::AttachmentKind;
use aura_ui::events::{AttachmentView, MessageData, MessageRole, UploadState};
use std::sync::Arc;

const REPLY: &str = "Read [the docs](https://example.com/docs) first.\n\n```sh\nls -la\n```";

/// A stage whose chat the window draws, with a message carrying an
/// image and a file and a reply with a link and code.
pub(super) fn native() -> Stage {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.tabs.front_mut().tui.set_host_chat(true);
    let mut sent = MessageData::new(MessageRole::User, "see [image 1] and [file 1]");
    sent.attachments = vec![
        view(AttachmentKind::Image, "shot.png", Some(png())),
        view(AttachmentKind::File, "notes.txt", None),
    ];
    stage.shell.commands([
        UiCommand::ShowMessage(sent),
        UiCommand::ShowMessage(MessageData::new(MessageRole::Assistant, REPLY)),
    ]);
    stage.draw();
    stage.draw();
    stage
}

fn png() -> Arc<[u8]> {
    let image = image::RgbaImage::from_pixel(64, 48, image::Rgba([10, 200, 10, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    Arc::from(bytes.into_inner())
}

fn view(kind: AttachmentKind, name: &str, preview: Option<Arc<[u8]>>) -> AttachmentView {
    AttachmentView {
        upload_id: None,
        kind,
        name: name.to_string(),
        media_type: "image/png".to_string(),
        bytes: 120,
        label: 1,
        workspace_path: String::new(),
        local_path: None,
        preview,
        state: UploadState::Stored,
    }
}

/// Where `want` is under the pointer, as the window's pointer gets it.
fn spot(stage: &Stage, want: impl Fn(&ChatHit) -> bool) -> Point {
    stage
        .shell
        .painter
        .chat()
        .find(want)
        .expect("painted somewhere")
}

fn click(stage: &mut Stage, at: Point) {
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
}

#[test]
fn a_link_is_a_hand_and_the_words_round_it_are_text() {
    let mut stage = native();
    let link = spot(&stage, |hit| matches!(hit, ChatHit::Link { .. }));
    stage.shell.pointer_moved(link);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer);
    let text = spot(&stage, |hit| matches!(hit, ChatHit::Text { .. }));
    stage.shell.pointer_moved(text);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Text);
    assert!(
        !stage.shell.tabs.front().tui.hovers_link(),
        "the terminal UI hears nothing of the pointer over the chat"
    );
}

#[test]
fn the_copy_button_copies_the_code() {
    let mut stage = native();
    let copy = spot(&stage, |hit| matches!(hit, ChatHit::Copy { .. }));
    click(&mut stage, copy);
    stage.draw();
    assert_eq!(
        stage.shell.take_effects(),
        [Effect::Copy("ls -la".to_string())]
    );
}

#[test]
fn a_sent_image_opens_in_the_viewer() {
    let mut stage = native();
    let image = spot(&stage, |hit| {
        matches!(hit, ChatHit::Attachment { index: 0, .. })
    });
    stage.shell.pointer_moved(image);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer);
    click(&mut stage, image);
    assert!(stage.shell.tabs.front().tui.detail_view().is_some());
}

#[test]
fn a_file_without_a_copy_opens_nothing() {
    let mut stage = native();
    let file = spot(&stage, |hit| {
        matches!(hit, ChatHit::Attachment { index: 1, .. })
    });
    click(&mut stage, file);
    assert!(stage.shell.tabs.front().tui.detail_view().is_none());
    assert!(stage.shell.take_effects().is_empty());
}

#[test]
fn a_group_of_steps_opens_and_closes_from_its_row() {
    let mut stage = native();
    let mut step = aura_ui_terminal::Message::activity(
        aura_ui_terminal::Activity::tool("c1", "read_file", "{\"path\":\"a.rs\"}"),
        false,
    );
    step.update_activity(|activity| activity.finish("read"));
    stage.shell.tabs.front_mut().tui.add_message(step);
    stage.draw();
    let rows = |stage: &Stage| {
        let view = stage.shell.tabs.front().tui.chat_view().unwrap();
        let block = view.doc.blocks.last().unwrap();
        (block.id, block.revision)
    };
    let before = rows(&stage);
    let toggle = spot(&stage, |hit| matches!(hit, ChatHit::Toggle { .. }));
    click(&mut stage, toggle);
    stage.draw();
    let after = rows(&stage);
    assert_eq!(before.0, after.0);
    assert_ne!(before.1, after.1, "the step opened");
}

#[test]
fn a_sent_images_thumbnail_is_decoded_and_painted() {
    let mut stage = native();
    for _ in 0..500 {
        if !stage.shell.painter.chat().waiting() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
        stage.shell.dirty = true;
        stage.draw();
    }
    stage.shell.dirty = true;
    let scene = stage.shell.frame(stage.now).clone();
    let images = scene
        .quads
        .iter()
        .filter(|quad| quad.fill == crate::scene::Fill::Image && quad.h > 30)
        .count();
    assert_eq!(images, 1, "the thumbnail, fitted to its box");
}
