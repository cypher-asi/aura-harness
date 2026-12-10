use super::*;
use crate::protocol::MessageAttachment;
use aura_core_types::attachments::MAX_FILE_BYTES;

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
    }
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

    let turn = build_user_message(&msg, workspace.path()).await.unwrap();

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
    let turn = build_user_message(&message("open these", files), workspace.path())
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

    let turn = build_user_message(&msg, workspace.path()).await.unwrap();

    assert_eq!(turn.attachments[0].name, "bashrc");
    assert!(workspace
        .path()
        .join(".aura/uploads/1764590000000-3fa2c1/bashrc")
        .is_file());
    assert!(!workspace.path().join(".bashrc").exists());
    assert!(!workspace.path().parent().unwrap().join(".bashrc").exists());
}

#[tokio::test]
async fn attachments_over_the_limit_or_with_a_bad_upload_id_are_refused() {
    let workspace = tempfile::tempdir().unwrap();
    let big = vec![0_u8; usize::try_from(MAX_FILE_BYTES).unwrap() + 1];
    let msg = message("x", vec![attachment("file", "big.bin", &big)]);
    let err = build_user_message(&msg, workspace.path())
        .await
        .unwrap_err();
    assert_eq!(err.code, "attachment_refused");
    assert!(err.message.contains("big.bin"), "{}", err.message);

    let mut bad = attachment("file", "a.txt", b"x");
    bad.upload_id = Some("../..".to_string());
    let err = build_user_message(&message("x", vec![bad]), workspace.path())
        .await
        .unwrap_err();
    assert_eq!(err.code, "attachment_refused");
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
    let turn = build_user_message(&message("read this", vec![text]), workspace.path())
        .await
        .unwrap();
    assert!(turn.attachments.is_empty());
    assert_eq!(
        turn.message.text_content(),
        "read this[File: notes.md]\n\n# hi"
    );
    assert!(!workspace.path().join(".aura").exists());
}
