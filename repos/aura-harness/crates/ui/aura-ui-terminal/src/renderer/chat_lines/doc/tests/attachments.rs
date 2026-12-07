use super::{built, outline, text};
use crate::components::{Message, MessageRole};
use crate::events::{AttachmentKind, AttachmentView};
use crate::view::chat::{BlockRole, Element};
use aura_core_types::attachments::UploadId;
use std::sync::Arc;

fn view(kind: AttachmentKind, name: &str, label: usize, upload: Option<&str>) -> AttachmentView {
    AttachmentView {
        upload_id: upload.map(|id| UploadId::parse(id).unwrap()),
        kind,
        name: name.to_string(),
        media_type: "image/png".to_string(),
        bytes: 2048,
        label,
        workspace_path: String::new(),
        local_path: None,
        preview: (kind == AttachmentKind::Image).then(|| Arc::from(vec![1_u8, 2, 3])),
        state: aura_ui::events::UploadState::Stored,
    }
}

#[test]
fn a_message_with_images_and_files_keeps_their_labels_and_keys() {
    let views = vec![
        view(AttachmentKind::Image, "a.png", 1, Some("1-abcdef")),
        view(AttachmentKind::File, "notes.txt", 1, Some("1-abcdef")),
        view(AttachmentKind::File, "b.pdf", 0, None),
    ];
    let message =
        Message::new(MessageRole::User, "look at [image 1] and [file 1]").with_attachments(views);
    let block = built(&message);
    assert_eq!(block.role, BlockRole::User);
    let Element::Paragraph(spans) = &block.elements[0] else {
        panic!("the text first");
    };
    assert!(text(spans).contains("[image 1]"), "chips stay in the text");
    let items = block.attachments();
    assert_eq!(items.len(), 3);
    assert_eq!(block.count_of(AttachmentKind::Image), 1);
    assert_eq!(items[0].chip().as_deref(), Some("[image 1]"));
    assert_eq!(items[1].chip().as_deref(), Some("[file 1]"));
    assert_eq!(items[2].chip(), None);
    assert!(items[0].has_thumbnail());
    assert!(!items[1].has_thumbnail());
    assert_eq!(
        items[1].key.upload_id.as_ref().map(UploadId::as_str),
        Some("1-abcdef")
    );
    assert_eq!(items[1].key.name, "notes.txt");
    assert_eq!(items[2].key.upload_id, None);
    assert_eq!(items[2].index, 2);
    assert_eq!(items[2].size(), "2 KB");
}

#[test]
fn file_cards_replace_only_their_marker_only_caption() {
    let file = view(AttachmentKind::File, "archive.zip", 3, None);
    for (caption, files) in [
        ("[file 3]", vec![file.clone()]),
        (
            "[file 3] [image 1]",
            vec![
                file.clone(),
                view(AttachmentKind::Image, "preview.png", 1, None),
            ],
        ),
        (
            " [file 3]\n\t[file 7] ",
            vec![
                file.clone(),
                view(AttachmentKind::File, "notes.txt", 7, None),
            ],
        ),
    ] {
        let count = files.len();
        let message = Message::new(MessageRole::User, caption).with_attachments(files);
        assert_eq!(outline(&built(&message)), [format!("attachments {count}")]);
        assert_eq!(message.content(), caption);
    }

    for caption in [
        "read [file 3]",
        "[file 3]!",
        "[file 2]",
        "[file 3] [file 3]",
    ] {
        let message = Message::new(MessageRole::User, caption).with_attachments(vec![file.clone()]);
        assert_eq!(
            outline(&built(&message)),
            [format!("p {caption}"), "attachments 1".to_string()]
        );
    }
}

#[test]
fn an_image_only_message_keeps_its_caption_and_preview() {
    let image = view(AttachmentKind::Image, "photo.png", 1, None);
    let message = Message::new(MessageRole::User, "[image 1]").with_attachments(vec![image]);
    let block = built(&message);
    assert_eq!(outline(&block), ["p [image 1]", "attachments 1"]);
    assert!(block.attachments()[0].has_thumbnail());
}
