use super::*;
use crate::protocol::MessageAttachment;
use aura_core_types::attachments::{AttachmentKind, UploadId, MAX_IMAGE_BYTES};
use aura_exec_tools::uploads::{IncomingPart, UploadStore};

fn attachment(type_: &str, name: &str, data: &[u8]) -> MessageAttachment {
    MessageAttachment {
        type_: type_.to_string(),
        media_type: if type_ == "image" {
            "image/png".to_string()
        } else {
            "application/pdf".to_string()
        },
        data: base64::engine::general_purpose::STANDARD.encode(data),
        name: Some(name.to_string()),
        source_url: None,
        upload_id: Some("1764590000000-3fa2c1".to_string()),
        label: Some(1),
        bytes: None,
    }
}

/// A received store nothing was sent to.
fn nothing_received() -> (tempfile::TempDir, UploadStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = UploadStore::new(dir.path().join("hub-uploads"));
    (dir, store)
}

fn message(content: &str, attachments: Vec<MessageAttachment>) -> UserMessage {
    UserMessage {
        content: content.to_string(),
        tool_hints: None,
        attachments: Some(attachments),
        origin: None,
    }
}

#[tokio::test]
async fn a_file_is_written_to_the_workspace_and_the_text_says_where() {
    let workspace = tempfile::tempdir().unwrap();
    let msg = message(
        "summarize [file 1]",
        vec![
            attachment("file", "report.pdf", b"%PDF"),
            attachment("image", "shot.png", b"\x89PNG"),
        ],
    );

    let turn = build_user_message(&msg, workspace.path(), &nothing_received().1)
        .await
        .unwrap();

    let names: Vec<&str> = turn.attachments.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["report.pdf", "shot.png"]);
    let path = workspace
        .path()
        .join(".aura/uploads/1764590000000-3fa2c1/report.pdf");
    assert_eq!(std::fs::read(path).unwrap(), b"%PDF");
    let [ContentBlock::Image { .. }, ContentBlock::Text { text }] = turn.message.content.as_slice()
    else {
        panic!("an image then the text: {:?}", turn.message.content);
    };
    assert!(text.starts_with("summarize [file 1]\n\nAttached files (in your workspace):"));
    assert!(
        text.contains("- [file 1] report.pdf, 4 B: .aura/uploads/1764590000000-3fa2c1/report.pdf")
    );
}

#[tokio::test]
async fn forwarded_binary_files_keep_the_granted_path_in_each_upload() {
    let workspace = tempfile::tempdir().unwrap();
    let file = |id: &str, data: &[u8]| {
        let mut att = attachment("file", "data.bin", data);
        att.upload_id = Some(id.to_owned());
        att.media_type = "application/octet-stream".into();
        att
    };
    let files = vec![
        file("a", b"\x00\xff"),
        file("b", b"\xfe\x00"),
        file("a", b"\x80"),
    ];
    let turn = build_user_message(
        &message("open these", files),
        workspace.path(),
        &nothing_received().1,
    )
    .await
    .unwrap();
    assert!(matches!(
        turn.message.content.as_slice(),
        [ContentBlock::Text { .. }]
    ));
    for (r, (path, expected)) in turn.attachments.iter().zip([
        (".aura/uploads/a/data.bin", &b"\x00\xff"[..]),
        (".aura/uploads/b/data.bin", &b"\xfe\x00"[..]),
        (".aura/uploads/a/data (2).bin", &b"\x80"[..]),
    ]) {
        assert_eq!(r.workspace_path(), path);
        assert_eq!(
            std::fs::read(workspace.path().join(path)).unwrap(),
            expected
        );
        assert!(turn.message.text_content().contains(path));
    }
    assert_eq!(turn.attachments.len(), 3);
}

#[tokio::test]
async fn a_hostile_name_stays_inside_the_uploads_folder() {
    let workspace = tempfile::tempdir().unwrap();
    let msg = message("x", vec![attachment("file", "../../../.bashrc", b"evil")]);

    let turn = build_user_message(&msg, workspace.path(), &nothing_received().1)
        .await
        .unwrap();

    assert_eq!(turn.attachments[0].name, "bashrc");
    assert!(workspace
        .path()
        .join(".aura/uploads/1764590000000-3fa2c1/bashrc")
        .is_file());
    assert!(!workspace.path().join(".bashrc").exists());
    assert!(!workspace.path().parent().unwrap().join(".bashrc").exists());
}

#[tokio::test]
async fn a_bad_upload_id_is_refused_and_a_file_over_the_old_limit_is_not() {
    let workspace = tempfile::tempdir().unwrap();
    let (_dir, received) = nothing_received();
    let mut bad = attachment("file", "a.txt", b"x");
    bad.upload_id = Some("../..".to_string());
    let err = build_user_message(&message("x", vec![bad]), workspace.path(), &received)
        .await
        .unwrap_err();
    assert_eq!(err.code, "attachment_refused");
    assert!(!workspace.path().join(".aura/uploads").exists());

    // 10 MiB was the limit; a node no longer refuses a file for its size.
    let big = vec![7_u8; 10 * 1024 * 1024 + 1];
    let msg = message("x", vec![attachment("file", "big.bin", &big)]);
    let turn = build_user_message(&msg, workspace.path(), &received)
        .await
        .unwrap();
    assert_eq!(turn.attachments[0].bytes, big.len() as u64);
}

#[tokio::test]
async fn an_inline_image_too_large_for_the_model_is_kept_as_a_file() {
    let workspace = tempfile::tempdir().unwrap();
    let mut huge = b"\x89PNG".to_vec();
    huge.resize(usize::try_from(MAX_IMAGE_BYTES).unwrap() + 1, 0);
    let msg = message("x", vec![attachment("image", "poster.png", &huge)]);
    let turn = build_user_message(&msg, workspace.path(), &nothing_received().1)
        .await
        .unwrap();
    assert_eq!(turn.attachments[0].kind, AttachmentKind::File);
    assert!(matches!(
        turn.message.content.as_slice(),
        [ContentBlock::Text { .. }]
    ));
}

/// `att` as the hub sends it once its bytes went ahead in parts.
fn sent_ahead(mut att: MessageAttachment, bytes: u64) -> MessageAttachment {
    att.data = String::new();
    att.bytes = Some(bytes);
    att
}

/// Receive `data` as the file `name` of the test upload, in two parts.
async fn receive(store: &UploadStore, name: &str, data: &[u8]) {
    let id = UploadId::parse("1764590000000-3fa2c1").unwrap();
    let size = data.len() as u64;
    let (first, rest) = data.split_at(data.len() / 2);
    for (offset, part) in [(0, first), (first.len() as u64, rest)] {
        let part = IncomingPart {
            offset,
            size,
            data: part,
        };
        store.receive_part(&id, name, part).await.unwrap();
    }
}

#[tokio::test]
async fn files_sent_ahead_of_the_message_move_to_the_workspace_and_images_are_shown() {
    let workspace = tempfile::tempdir().unwrap();
    let (dir, received) = nothing_received();
    // Over the 10 MiB there used to be, to show no size is refused.
    let big: Vec<u8> = (0..11 * 1024 * 1024_usize)
        .map(|i| u8::try_from(i % 251).unwrap())
        .collect();
    receive(&received, "data set.bin", &big).await;
    receive(&received, "shot.png", b"\x89PNG-bytes").await;
    let msg = message(
        "look at [file 1] and [image 1]",
        vec![
            sent_ahead(attachment("file", "data set.bin", b""), big.len() as u64),
            sent_ahead(attachment("image", "shot.png", b""), 10),
        ],
    );

    let turn = build_user_message(&msg, workspace.path(), &received)
        .await
        .unwrap();

    let placed = workspace
        .path()
        .join(".aura/uploads/1764590000000-3fa2c1/data set.bin");
    assert_eq!(std::fs::read(placed).unwrap(), big, "intact");
    let [ContentBlock::Image { source }, ContentBlock::Text { text }] =
        turn.message.content.as_slice()
    else {
        panic!("an image then the text: {:?}", turn.message.content);
    };
    let shown = base64::engine::general_purpose::STANDARD
        .decode(&source.data)
        .unwrap();
    assert_eq!(shown, b"\x89PNG-bytes");
    assert!(text.contains("data set.bin, 11 MiB"), "{text}");
    assert_eq!(turn.attachments[0].bytes, big.len() as u64);
    // What was received is gone once the workspace has it.
    let left = dir.path().join("hub-uploads/1764590000000-3fa2c1");
    assert!(!left.exists(), "the received copy is removed");

    // The same message again (a turn sent again) finds them in place.
    let again = build_user_message(&msg, workspace.path(), &received).await;
    assert_eq!(again.unwrap().attachments.len(), 2);
}

#[tokio::test]
async fn a_file_that_never_arrived_or_of_another_size_refuses_the_message() {
    let workspace = tempfile::tempdir().unwrap();
    let (_dir, received) = nothing_received();
    let missing = sent_ahead(attachment("file", "gone.bin", b""), 5);
    let err = build_user_message(&message("x", vec![missing]), workspace.path(), &received)
        .await
        .unwrap_err();
    assert_eq!(err.code, "attachment_refused");
    assert!(err.message.contains("did not arrive"), "{}", err.message);

    receive(&received, "short.bin", b"1234").await;
    let wrong = sent_ahead(attachment("file", "short.bin", b""), 5);
    let err = build_user_message(&message("x", vec![wrong]), workspace.path(), &received)
        .await
        .unwrap_err();
    assert!(err.message.contains("did not arrive"), "{}", err.message);

    // A name that isn't the one it was received under is never looked up.
    let hostile = sent_ahead(attachment("file", "../short.bin", b""), 4);
    let err = build_user_message(&message("x", vec![hostile]), workspace.path(), &received)
        .await
        .unwrap_err();
    assert!(err.message.contains("not the name"), "{}", err.message);
    assert!(!workspace.path().join(".aura/uploads").exists());
}

#[tokio::test]
async fn source_urls_on_local_or_private_addresses_are_not_fetched() {
    for url in [
        "https://169.254.169.254/latest/meta-data",
        "https://localhost:9443/upload.png",
        "https://[::ffff:10.0.0.1]/upload.png",
    ] {
        let err = fetch_attachment_data(url).await.unwrap_err();
        assert!(
            err.contains("is a local or private address"),
            "{url}: {err}"
        );
    }
}

#[tokio::test]
async fn text_attachments_without_an_upload_id_are_inlined_as_before() {
    let workspace = tempfile::tempdir().unwrap();
    let mut text = attachment("text", "notes.md", b"# hi");
    text.upload_id = None;
    let turn = build_user_message(
        &message("read this", vec![text]),
        workspace.path(),
        &nothing_received().1,
    )
    .await
    .unwrap();
    assert!(turn.attachments.is_empty());
    assert_eq!(
        turn.message.text_content(),
        "read this[File: notes.md]\n\n# hi"
    );
    assert!(!workspace.path().join(".aura").exists());
}
