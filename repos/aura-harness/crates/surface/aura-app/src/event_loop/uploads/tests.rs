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
async fn a_file_over_the_old_limit_is_staged_and_only_a_count_is_refused() {
    let data = tempfile::tempdir().unwrap();
    let store = UploadStore::new(data.path().join("uploads"));
    // 11 MiB: over the 10 MiB there used to be.
    let big = vec![0_u8; 11 * 1024 * 1024];
    let refs = stage_in(
        &store,
        &[attachment(AttachmentKind::File, "big.iso", &big, 1)],
    )
    .await
    .unwrap();
    assert_eq!(refs[0].bytes, big.len() as u64);

    let many: Vec<_> = (0..11)
        .map(|i| attachment(AttachmentKind::File, "a.txt", b"x", i))
        .collect();
    let problem = stage_in(&store, &many).await.unwrap_err();
    assert!(problem.contains("at most 10 attachments"), "{problem}");
}

/// A file of `bytes` bytes with a pattern at `path`, attached by its
/// path as the UI attaches a large one.
fn by_path(path: &Path, bytes: usize) -> (Attachment, Vec<u8>) {
    let contents: Vec<u8> = (0..bytes).map(|i| u8::try_from(i % 251).unwrap()).collect();
    std::fs::write(path, &contents).unwrap();
    let attachment = Attachment {
        kind: AttachmentKind::File,
        name: path.file_name().unwrap().to_string_lossy().into_owned(),
        media_type: "application/octet-stream".to_string(),
        data: AttachmentData::File {
            path: path.to_path_buf(),
            bytes: bytes as u64,
        },
        label: 1,
    };
    (attachment, contents)
}

#[tokio::test]
async fn a_file_attached_by_its_path_reaches_a_local_workspace_and_a_cloud_turn_by_path() {
    let data = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let store = UploadStore::new(data.path().join("uploads"));
    // 12 MiB and a bit, over the old limit.
    let (attachment, contents) = by_path(&data.path().join("disk.img"), 12 * 1024 * 1024 + 7);

    let refs = stage_in(&store, std::slice::from_ref(&attachment))
        .await
        .unwrap();
    assert_eq!(refs[0].bytes, contents.len() as u64);

    let delivered = deliver_local(&store, workspace.path(), &refs).await;
    assert!(delivered.failed.is_empty(), "{:?}", delivered.failed);
    assert!(delivered.images.is_empty());
    let placed = workspace.path().join(refs[0].workspace_path());
    assert!(std::fs::read(placed).unwrap() == contents, "intact");
    assert!(delivered.text("see [file 1]").contains("disk.img, 12 MiB"));

    // A cloud turn carries where the file is, never its bytes.
    let (uploads, failed) = for_node(&store, &refs).await;
    assert!(failed.is_empty(), "{failed:?}");
    let [upload] = uploads.as_slice() else {
        panic!("one upload: {uploads:?}");
    };
    assert_eq!(upload.reference, refs[0]);
    assert_eq!(Some(upload.path.clone()), store.local_path(&refs[0]));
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
async fn a_cloud_turn_gets_where_its_attachments_are_in_the_store() {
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

    let (uploads, failed) = for_node(&store, &refs).await;

    assert_eq!(uploads.len(), 2);
    assert_eq!(uploads[0].reference, refs[0]);
    assert_eq!(std::fs::read(&uploads[0].path).unwrap(), b"\x89PNG");
    assert_eq!(uploads[1].reference.name, "notes.md");
    assert_eq!(std::fs::read(&uploads[1].path).unwrap(), b"# hi");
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
    })] = commands.as_slice()
    else {
        panic!("a failure and a warning: {commands:?}");
    };
    assert_eq!(reason, "disk full");
    assert_eq!(attachments.len(), 2);
    assert!(attachments.iter().all(|view| view.preview.is_none()));
    assert_eq!(attachments[0].name, "notes.md");
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([10, 200, 30, 128]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

fn size_of(png: &[u8]) -> (u32, u32) {
    let image = image::load_from_memory(png).unwrap();
    (image.width(), image.height())
}

#[tokio::test]
async fn staging_an_image_keeps_the_original_and_adds_a_small_thumbnail() {
    let data = tempfile::tempdir().unwrap();
    let store = UploadStore::new(data.path().join("uploads"));
    let big = png(2000, 1000);
    let small = png(100, 40);
    let refs = stage_in(
        &store,
        &[
            attachment(AttachmentKind::Image, "big.png", &big, 1),
            attachment(AttachmentKind::Image, "small.png", &small, 2),
            attachment(AttachmentKind::File, "notes.md", b"# hi", 1),
        ],
    )
    .await
    .unwrap();

    assert_eq!(store.read(&refs[0]).await.unwrap(), big, "byte for byte");
    let thumb = std::fs::read(store.local_thumbnail(&refs[0]).unwrap()).unwrap();
    assert_eq!(size_of(&thumb), (512, 256), "fits 512 px, aspect kept");
    assert!(thumb.len() < big.len());
    let thumb = std::fs::read(store.local_thumbnail(&refs[1]).unwrap()).unwrap();
    assert_eq!(size_of(&thumb), (100, 40), "never enlarged");
    assert_eq!(store.local_thumbnail(&refs[2]), None, "files get none");
}

#[tokio::test]
async fn bytes_that_are_no_image_get_no_thumbnail_and_still_stage() {
    let data = tempfile::tempdir().unwrap();
    let store = UploadStore::new(data.path().join("uploads"));
    let refs = stage_in(
        &store,
        &[attachment(AttachmentKind::Image, "x.png", b"\x89PNG", 1)],
    )
    .await
    .unwrap();
    assert_eq!(store.read(&refs[0]).await.unwrap(), b"\x89PNG");
    assert_eq!(store.local_thumbnail(&refs[0]), None);
}

#[tokio::test]
async fn a_reloaded_chat_shows_the_thumbnail_and_keeps_the_original_for_the_viewer() {
    use aura_ui::events::{AttachmentView, MessageData, MessageRole};
    let data = tempfile::tempdir().unwrap();
    let store = UploadStore::new(data.path().join("uploads"));
    let big = png(1200, 600);
    let refs = stage_in(
        &store,
        &[
            attachment(AttachmentKind::Image, "new.png", &big, 1),
            attachment(AttachmentKind::Image, "old.png", &big, 2),
        ],
    )
    .await
    .unwrap();
    // An image stored before thumbnails were has none.
    std::fs::remove_file(store.local_thumbnail(&refs[1]).unwrap()).unwrap();
    let mut message = MessageData::new(MessageRole::User, "see");
    message.attachments = refs.iter().map(AttachmentView::from).collect();

    let chat = with_local_copies(&store, vec![message]);

    let views = &chat[0].attachments;
    let thumb = views[0].preview.as_deref().unwrap();
    assert_eq!(size_of(thumb), (512, 256), "the thumbnail is shown inline");
    assert_eq!(
        views[0].local_path,
        store.local_path(&refs[0]),
        "the viewer reads the original"
    );
    assert_eq!(
        views[1].preview.as_deref(),
        Some(big.as_slice()),
        "an old upload falls back to its original"
    );
}

#[tokio::test]
async fn the_hub_store_without_a_token_stages_delivers_and_sends_to_a_node() {
    let data = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let store = store_in(data.path());
    let refs = stage_in(
        &store,
        &[attachment(AttachmentKind::Image, "shot.png", b"\x89PNG", 1)],
    )
    .await
    .unwrap();

    let delivered = deliver_local(&store, workspace.path(), &refs).await;
    assert!(delivered.failed.is_empty(), "{:?}", delivered.failed);
    assert_eq!(delivered.images.len(), 1);
    let placed = workspace.path().join(refs[0].workspace_path());
    assert_eq!(std::fs::read(placed).unwrap(), b"\x89PNG");

    let (uploads, failed) = for_node(&store, &refs).await;
    assert!(failed.is_empty(), "{failed:?}");
    let [sent] = uploads.as_slice() else {
        panic!("one upload for the node: {uploads:?}");
    };
    assert_eq!(sent.reference, refs[0]);
    assert_eq!(std::fs::read(&sent.path).unwrap(), b"\x89PNG");
}
