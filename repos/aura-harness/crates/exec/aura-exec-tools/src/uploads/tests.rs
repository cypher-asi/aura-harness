use super::*;
use aura_core_types::attachments::{AttachmentLimitError, MAX_ATTACHMENTS, MAX_FILE_BYTES};

fn new<'a>(name: &'a str, kind: AttachmentKind, data: &'a [u8]) -> NewAttachment<'a> {
    NewAttachment {
        name,
        media_type: match kind {
            AttachmentKind::Image => "image/png",
            AttachmentKind::File => "text/plain",
        },
        kind,
        label: 1,
        data,
    }
}

#[tokio::test]
async fn staging_round_trips_and_sanitizes_names() {
    let dir = tempfile::tempdir().unwrap();
    let store = UploadStore::new(dir.path().join("uploads"));
    let refs = store
        .stage_all(
            1_764_590_000_000,
            &[
                new("../../etc/passwd", AttachmentKind::File, b"root"),
                new("notes.txt", AttachmentKind::File, b"one"),
                new("NOTES.txt", AttachmentKind::File, b"two"),
            ],
        )
        .await
        .unwrap();
    let names: Vec<&str> = refs.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["passwd", "notes.txt", "NOTES (2).txt"]);
    assert!(refs.iter().all(|r| r.upload_id == refs[0].upload_id));
    assert_eq!(store.read(&refs[0]).await.unwrap(), b"root");
    assert_eq!(store.read(&refs[2]).await.unwrap(), b"two");
    let local = store.local_path(&refs[1]).unwrap();
    assert!(local.starts_with(dir.path().join("uploads")));
    assert_eq!(std::fs::read(local).unwrap(), b"one");
    assert!(
        !dir.path().join("etc").exists(),
        "nothing lands outside the store"
    );
}

#[tokio::test]
async fn read_rejects_truncated_local_original() {
    let dir = tempfile::tempdir().unwrap();
    let store = UploadStore::new(dir.path());
    let reference = store
        .stage_all(1, &[new("input.bin", AttachmentKind::File, &[0, 0xff])])
        .await
        .unwrap()
        .remove(0);
    std::fs::write(store.local_path(&reference).unwrap(), [0]).unwrap();
    assert!(
        matches!(store.read(&reference).await, Err(UploadError::Io { source, .. }) if source.kind() == io::ErrorKind::InvalidData)
    );
}

#[tokio::test]
async fn staging_refuses_a_message_over_the_limits_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = UploadStore::new(dir.path().join("uploads"));
    let big = vec![0_u8; usize::try_from(MAX_FILE_BYTES).unwrap() + 1];
    let err = store
        .stage_all(1, &[new("big.bin", AttachmentKind::File, &big)])
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        UploadError::Limit(AttachmentLimitError::FileTooLarge { .. })
    ));
    assert!(err.to_string().contains("big.bin"));
    let many: Vec<_> = (0..=MAX_ATTACHMENTS)
        .map(|_| new("a.txt", AttachmentKind::File, b"x"))
        .collect();
    assert!(matches!(
        store.stage_all(1, &many).await,
        Err(UploadError::Limit(AttachmentLimitError::TooMany { .. }))
    ));
    assert!(!dir.path().join("uploads").exists());
}

#[tokio::test]
async fn a_reference_with_a_path_for_a_name_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = UploadStore::new(dir.path());
    let mut reference = store
        .stage_all(1, &[new("a.txt", AttachmentKind::File, b"x")])
        .await
        .unwrap()
        .remove(0);
    reference.name = "../a.txt".to_string();
    assert!(matches!(
        store.read(&reference).await,
        Err(UploadError::BadName { .. })
    ));
    assert!(store.local_path(&reference).is_none());
    assert!(matches!(
        place_in_workspace(dir.path(), &reference, b"x").await,
        Err(UploadError::BadName { .. })
    ));
}

#[tokio::test]
async fn placing_in_a_workspace_writes_the_file_and_a_gitignore() {
    let workspace = tempfile::tempdir().unwrap();
    let store = UploadStore::new(tempfile::tempdir().unwrap().keep());
    let reference = store
        .stage_all(7, &[new("shot.png", AttachmentKind::Image, b"png")])
        .await
        .unwrap()
        .remove(0);
    let path = place_in_workspace(workspace.path(), &reference, b"png")
        .await
        .unwrap();
    let expected = workspace
        .path()
        .canonicalize()
        .unwrap()
        .join(reference.workspace_path());
    assert_eq!(path, expected);
    assert_eq!(std::fs::read(&path).unwrap(), b"png");
    let ignore =
        std::fs::read_to_string(workspace.path().join(".aura/uploads/.gitignore")).unwrap();
    assert!(ignore.lines().any(|line| line == "*"));
    // Writing again replaces the file.
    place_in_workspace(workspace.path(), &reference, b"new")
        .await
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"new");
    let _ = std::fs::remove_dir_all(store.root());
}

#[cfg(unix)]
mod symlinks {
    use super::*;
    use std::os::unix::fs::symlink;

    fn reference() -> AttachmentRef {
        AttachmentRef {
            upload_id: UploadId::parse("1-abcdef").unwrap(),
            name: "a.txt".to_string(),
            media_type: "text/plain".to_string(),
            kind: AttachmentKind::File,
            bytes: 1,
            label: 0,
        }
    }

    #[tokio::test]
    async fn a_symlinked_aura_folder_cannot_lead_out_of_the_workspace() {
        let workspace = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        symlink(outside.path(), workspace.path().join(".aura")).unwrap();
        let err = place_in_workspace(workspace.path(), &reference(), b"x")
            .await
            .unwrap_err();
        assert!(matches!(err, UploadError::Escape { .. }), "{err}");
        assert_eq!(
            std::fs::read_dir(outside.path()).unwrap().count(),
            0,
            "nothing is created where the symlink leads"
        );
    }

    #[tokio::test]
    async fn a_symlinked_uploads_folder_cannot_lead_out_of_the_workspace() {
        let workspace = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::create_dir(workspace.path().join(".aura")).unwrap();
        symlink(outside.path(), workspace.path().join(".aura/uploads")).unwrap();
        let err = place_in_workspace(workspace.path(), &reference(), b"x")
            .await
            .unwrap_err();
        assert!(matches!(err, UploadError::Escape { .. }), "{err}");
        assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn a_symlinked_upload_folder_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        symlink(outside.path(), root.path().join("1-abcdef")).unwrap();
        let store = UploadStore::new(root.path());
        let err = store.put(&reference(), b"x").await.unwrap_err();
        assert!(matches!(err, UploadError::Escape { .. }), "{err}");
        assert!(!outside.path().join("a.txt").exists());
    }

    #[tokio::test]
    async fn a_symlink_at_the_target_is_replaced_not_followed() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let victim = outside.path().join("victim");
        std::fs::write(&victim, b"keep").unwrap();
        std::fs::create_dir(root.path().join("1-abcdef")).unwrap();
        symlink(&victim, root.path().join("1-abcdef/a.txt")).unwrap();
        let store = UploadStore::new(root.path());
        store.put(&reference(), b"x").await.unwrap();
        assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
        assert_eq!(store.read(&reference()).await.unwrap(), b"x");
    }
}

#[tokio::test]
async fn a_thumbnail_is_kept_beside_the_original_under_a_hidden_name() {
    let dir = tempfile::tempdir().unwrap();
    let store = UploadStore::new(dir.path().join("uploads"));
    let reference = store
        .stage_all(1, &[new("shot.png", AttachmentKind::Image, b"original")])
        .await
        .unwrap()
        .remove(0);
    assert_eq!(store.local_thumbnail(&reference), None, "none made yet");
    let written = store.put_thumbnail(&reference, b"small").await.unwrap();
    let original = store.local_path(&reference).unwrap();
    assert_eq!(written.parent(), original.parent(), "beside the original");
    assert_eq!(
        written.file_name().unwrap().to_str().unwrap(),
        ".shot.png.thumb.png"
    );
    assert_eq!(store.local_thumbnail(&reference), Some(written.clone()));
    assert_eq!(std::fs::read(written).unwrap(), b"small");
    assert_eq!(
        store.read(&reference).await.unwrap(),
        b"original",
        "the original is untouched"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_thumbnail_is_refused_in_a_symlinked_upload_folder() {
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), root.path().join("1-abcdef")).unwrap();
    let store = UploadStore::new(root.path());
    let reference = AttachmentRef {
        upload_id: UploadId::parse("1-abcdef").unwrap(),
        name: "a.png".to_string(),
        media_type: "image/png".to_string(),
        kind: AttachmentKind::Image,
        bytes: 1,
        label: 1,
    };
    let err = store.put_thumbnail(&reference, b"x").await.unwrap_err();
    assert!(matches!(err, UploadError::Escape { .. }), "{err}");
    assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
}
