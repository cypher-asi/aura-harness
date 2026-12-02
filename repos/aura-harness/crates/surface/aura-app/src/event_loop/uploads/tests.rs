use super::*;
use aura_ui::events::AttachmentKind;

fn attachment(kind: AttachmentKind, name: &str, data: &[u8], label: usize) -> Attachment {
    Attachment {
        kind,
        name: name.to_string(),
        media_type: match kind {
            AttachmentKind::Image => "image/png".to_string(),
            AttachmentKind::File => "text/plain".to_string(),
        },
        data: data.into(),
        label,
    }
}

#[tokio::test]
async fn a_local_turn_gets_image_blocks_the_note_and_the_files_in_its_workspace() {
    let data = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let store = UploadStore::new(data.path().join("uploads"));
    let refs = stage_in(
        &store,
        &[
            attachment(AttachmentKind::File, "notes.md", b"# hi", 1),
            attachment(AttachmentKind::Image, "shot.png", b"\x89PNG", 1),
        ],
    )
    .await
    .unwrap();

    let delivered = deliver_local(&store, workspace.path(), &refs).await;

    assert!(delivered.failed.is_empty(), "{:?}", delivered.failed);
    assert_eq!(delivered.placed, refs);
    let [ContentBlock::Image { source }] = delivered.images.as_slice() else {
        panic!("one image block: {:?}", delivered.images);
    };
    assert_eq!(source.media_type, "image/png");
    assert_eq!(source.data, "iVBORw==");
    let text = delivered.text("look");
    assert!(text.starts_with("look\n\nAttached files (in your workspace):"));
    assert!(text.contains(&format!(
        "[file 1] notes.md, 4 B: {}",
        refs[0].workspace_path()
    )));
    assert!(text.contains("(shown above)"));
    let notes = workspace.path().join(refs[0].workspace_path());
    assert_eq!(std::fs::read(notes).unwrap(), b"# hi");
    let ignore = workspace.path().join(".aura/uploads/.gitignore");
    assert!(std::fs::read_to_string(ignore).unwrap().contains('*'));
}

#[tokio::test]
async fn a_missing_upload_is_said_not_dropped_silently() {
    let data = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let store = UploadStore::new(data.path().join("uploads"));
    let refs = stage_in(
        &store,
        &[attachment(AttachmentKind::File, "gone.txt", b"x", 1)],
    )
    .await
    .unwrap();
    std::fs::remove_dir_all(store.root()).unwrap();

    let delivered = deliver_local(&store, workspace.path(), &refs).await;

    assert!(delivered.placed.is_empty());
    assert_eq!(delivered.failed.len(), 1);
    let text = delivered.text("see");
    assert!(text.contains("could not be delivered"));
    assert!(text.contains("- gone.txt: "));
}

#[tokio::test]
async fn staging_over_a_limit_says_which_file() {
    let data = tempfile::tempdir().unwrap();
    let store = UploadStore::new(data.path().join("uploads"));
    let big = vec![0_u8; 11 * 1024 * 1024];
    let problem = stage_in(
        &store,
        &[attachment(AttachmentKind::File, "big.iso", &big, 1)],
    )
    .await
    .unwrap_err();
    assert!(problem.contains("big.iso"), "{problem}");
    assert!(problem.contains("10 MiB"), "{problem}");
}

#[tokio::test]
async fn a_reloaded_chat_finds_its_copies_and_reads_image_thumbnails() {
    use aura_ui::events::{AttachmentView, MessageData, MessageRole};
    let data = tempfile::tempdir().unwrap();
    let store = UploadStore::new(data.path().join("uploads"));
    let refs = stage_in(
        &store,
        &[
            attachment(AttachmentKind::Image, "shot.png", b"\x89PNG", 1),
            attachment(AttachmentKind::File, "notes.md", b"# hi", 1),
        ],
    )
    .await
    .unwrap();
    let mut message = MessageData::new(MessageRole::User, "see");
    message.attachments = refs.iter().map(AttachmentView::from).collect();
    let mut gone = message.attachments[1].clone();
    gone.workspace_path = ".aura/uploads/1-abcdef/gone.md".to_string();
    let mut hostile = gone.clone();
    hostile.workspace_path = ".aura/uploads/../../etc/passwd".to_string();
    message.attachments.extend([gone, hostile]);

    let chat = with_local_copies(&store, vec![message]);

    let views = &chat[0].attachments;
    assert_eq!(views[0].preview.as_deref(), Some(&b"\x89PNG"[..]));
    assert!(views[0].local_path.is_some());
    assert!(views[1].local_path.is_some());
    assert_eq!(views[1].preview, None, "files get no thumbnail");
    assert_eq!(views[2].local_path, None, "a copy that is gone");
    assert_eq!(views[3].local_path, None, "a path that isn't an upload's");
}

#[tokio::test]
async fn a_cloud_turn_gets_its_attachments_read_from_the_store() {
    let data = tempfile::tempdir().unwrap();
    let store = UploadStore::new(data.path().join("uploads"));
    let mut refs = stage_in(
        &store,
        &[
            attachment(AttachmentKind::Image, "shot.png", b"\x89PNG", 2),
            attachment(AttachmentKind::File, "notes.md", b"# hi", 0),
        ],
    )
    .await
    .unwrap();
    let mut gone = refs[1].clone();
    gone.name = "gone.md".to_string();
    refs.push(gone);

    let (wire, failed) = for_node(&store, &refs).await;

    assert_eq!(wire.len(), 2);
    assert_eq!(wire[0].type_, "image");
    assert_eq!(wire[0].data, "iVBORw==");
    assert_eq!(wire[0].label, Some(2));
    assert_eq!(
        wire[0].upload_id.as_deref(),
        Some(refs[0].upload_id.as_str())
    );
    assert_eq!(wire[1].type_, "file");
    assert_eq!(wire[1].name.as_deref(), Some("notes.md"));
    assert_eq!(wire[1].label, None, "no chip, no label");
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].0, "gone.md");
}

#[tokio::test]
async fn the_chat_is_told_when_attachments_are_stored_or_fail() {
    let data = tempfile::tempdir().unwrap();
    let store = UploadStore::new(data.path().join("uploads"));
    let sent = [
        attachment(AttachmentKind::File, "notes.md", b"# hi", 1),
        attachment(AttachmentKind::Image, "shot.png", b"\x89PNG", 1),
    ];
    let staged = stage_in(&store, &sent).await;

    let commands = staged_commands(&store, &sent, &staged);
    let [UiCommand::Uploads(UploadOutcome::Stored(views))] = commands.as_slice() else {
        panic!("one stored command");
    };
    assert_eq!(views.len(), 2);
    assert!(views.iter().all(|view| view.upload_id.is_some()));
    assert_eq!((views[1].kind, views[1].label), (AttachmentKind::Image, 1));
    let copy = views[0].local_path.as_deref().expect("where the copy is");
    assert_eq!(std::fs::read(copy).unwrap(), b"# hi");

    let failed = Err("disk full".to_string());
    let commands = staged_commands(&store, &sent, &failed);
    let [UiCommand::Uploads(UploadOutcome::Failed {
        attachments,
        reason,
    }), UiCommand::ShowWarning(warning)] = commands.as_slice()
    else {
        panic!("a failure and a warning: {commands:?}");
    };
    assert_eq!(reason, "disk full");
    assert!(warning.contains("without its attachments: disk full"));
    assert_eq!(attachments.len(), 2);
    assert!(attachments.iter().all(|view| view.preview.is_none()));
    assert_eq!(attachments[0].name, "notes.md");
}
