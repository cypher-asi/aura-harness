//! Uploads that are files on disk: staged, placed and read back by path,
//! whatever their size.

use super::*;
use crate::uploads::write::{self, timeout_for};

/// `len` bytes with a pattern, so a copy that drops or repeats a step
/// shows.
fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| u8::try_from(i % 251).unwrap()).collect()
}

fn by_path<'a>(name: &'a str, path: &'a Path, bytes: u64) -> NewAttachment<'a> {
    NewAttachment {
        name,
        media_type: "application/octet-stream",
        kind: AttachmentKind::File,
        label: 1,
        data: UploadData::File { path, bytes },
    }
}

/// The names left in `dir` that aren't `name`: half-written files.
fn leftovers(dir: &Path, name: &str) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|found| found != name && found != ".gitignore")
        .collect()
}

#[tokio::test]
async fn a_file_over_the_old_limit_is_staged_and_placed_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    // 12 MiB and a bit: over the 10 MiB there used to be, and not a
    // multiple of a copy step.
    let bytes = pattern(12 * 1024 * 1024 + 4321);
    let source = dir.path().join("disk image.bin");
    std::fs::write(&source, &bytes).unwrap();
    let store = UploadStore::new(dir.path().join("uploads"));

    let reference = store
        .stage_all(7, &[by_path("disk image.bin", &source, bytes.len() as u64)])
        .await
        .unwrap()
        .remove(0);

    assert_eq!(reference.bytes, bytes.len() as u64);
    let kept = store.ensure_local(&reference).await.unwrap();
    assert_eq!(std::fs::read(&kept).unwrap(), bytes);
    assert_eq!(std::fs::read(&source).unwrap(), bytes, "the original stays");
    assert!(leftovers(kept.parent().unwrap(), &reference.name).is_empty());

    let placed = place_file_in_workspace(workspace.path(), &reference, &kept)
        .await
        .unwrap();
    assert!(placed.ends_with(reference.workspace_path()));
    assert_eq!(std::fs::read(&placed).unwrap(), bytes);
    assert!(leftovers(placed.parent().unwrap(), &reference.name).is_empty());
    let ignore = workspace.path().join(".aura/uploads/.gitignore");
    assert!(ignore.is_file(), "uploads are never committed");

    // It is moved as a file, never loaded: reading it whole is refused.
    assert!(matches!(
        store.read(&reference).await,
        Err(UploadError::TooLarge { .. })
    ));
}

#[tokio::test]
async fn the_size_recorded_is_what_was_copied_not_what_was_said() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("grown.log");
    std::fs::write(&source, b"twelve bytes").unwrap();
    let store = UploadStore::new(dir.path().join("uploads"));
    // The file grew after it was picked at 3 bytes.
    let reference = store
        .stage_all(1, &[by_path("grown.log", &source, 3)])
        .await
        .unwrap()
        .remove(0);
    assert_eq!(reference.bytes, 12);
    assert_eq!(store.read(&reference).await.unwrap(), b"twelve bytes");
}

#[tokio::test]
async fn a_source_that_is_gone_or_no_file_fails_naming_it_and_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = UploadStore::new(dir.path().join("uploads"));
    let gone = dir.path().join("gone.bin");
    let err = store
        .stage_all(1, &[by_path("gone.bin", &gone, 5)])
        .await
        .unwrap_err();
    assert!(err.is_missing(), "{err}");
    assert!(err.to_string().contains("gone.bin"), "{err}");

    let folder = dir.path().join("a folder");
    std::fs::create_dir(&folder).unwrap();
    let reference = AttachmentRef {
        upload_id: UploadId::parse("1-abcdef").unwrap(),
        name: "folder.bin".to_string(),
        media_type: "application/octet-stream".to_string(),
        kind: AttachmentKind::File,
        bytes: 1,
        label: 0,
    };
    let err = store.put_file(&reference, &folder).await.unwrap_err();
    assert!(err.to_string().contains("a folder"), "{err}");
    assert_eq!(store.local_path(&reference), None);
    let upload = store.root().join("1-abcdef");
    assert!(
        !upload.exists() || leftovers(&upload, "").is_empty(),
        "no half-written file is left"
    );
}

#[tokio::test]
async fn a_store_copy_of_another_size_is_not_placed() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = tempfile::tempdir().unwrap();
    let source = dir.path().join("a.bin");
    std::fs::write(&source, b"12345").unwrap();
    let store = UploadStore::new(dir.path().join("uploads"));
    let reference = store
        .stage_all(1, &[by_path("a.bin", &source, 5)])
        .await
        .unwrap()
        .remove(0);
    let kept = store.ensure_local(&reference).await.unwrap();
    std::fs::write(&kept, b"123").unwrap();

    let err = store.ensure_local(&reference).await.unwrap_err();
    assert!(err.to_string().contains("size differs"), "{err}");
    let err = place_file_in_workspace(workspace.path(), &reference, &kept)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("size differs"), "{err}");
    assert!(!workspace.path().join(reference.workspace_path()).exists());
}

#[cfg(unix)]
#[tokio::test]
async fn a_file_is_not_placed_through_a_symlinked_uploads_folder() {
    let workspace = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("a.bin");
    std::fs::write(&source, b"x").unwrap();
    std::os::unix::fs::symlink(outside.path(), workspace.path().join(".aura")).unwrap();
    let reference = AttachmentRef {
        upload_id: UploadId::parse("1-abcdef").unwrap(),
        name: "a.bin".to_string(),
        media_type: "application/octet-stream".to_string(),
        kind: AttachmentKind::File,
        bytes: 1,
        label: 0,
    };
    let err = place_file_in_workspace(workspace.path(), &reference, &source)
        .await
        .unwrap_err();
    assert!(matches!(err, UploadError::Escape { .. }), "{err}");
    assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
}

#[test]
fn a_copy_stops_at_its_deadline_and_the_time_allowed_grows_with_the_size() {
    assert_eq!(timeout_for(0), IO_TIMEOUT);
    assert_eq!(timeout_for(1024 * 1024 - 1), IO_TIMEOUT);
    assert_eq!(
        timeout_for(300 * 1024 * 1024),
        IO_TIMEOUT + Duration::from_secs(300)
    );
    // No size overflows it.
    assert!(timeout_for(u64::MAX) > IO_TIMEOUT);

    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("big.bin");
    std::fs::write(&source, pattern(3 * 1024 * 1024)).unwrap();
    let reference = AttachmentRef {
        upload_id: UploadId::parse("1-abcdef").unwrap(),
        name: "big.bin".to_string(),
        media_type: "application/octet-stream".to_string(),
        kind: AttachmentKind::File,
        bytes: 3 * 1024 * 1024,
        label: 0,
    };
    let root = dir.path().join("uploads");
    // A deadline already passed: the copy gives up after its first step.
    let err = write::confined_copy(&root, &reference, &source, Instant::now()).unwrap_err();
    assert!(matches!(err, UploadError::TimedOut { .. }), "{err}");
    assert!(leftovers(&root.join("1-abcdef"), "").is_empty());
}
