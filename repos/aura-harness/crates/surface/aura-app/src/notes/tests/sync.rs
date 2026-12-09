//! Sync through the running service and its worker, against the stub of
//! textcat's cloud.

use super::{paths, NotesHandle, TextcatSource};
use aura_store_notes::sync::stub::StubCloud;
use aura_ui::events::{NotesRequest, NotesUpdate, RootSync, RootView, SyncStatus};
use aura_ui::UiCommand;
use std::time::Duration;
use tokio::sync::mpsc;

const TOKEN: &str = "zos-token";

/// The first update `pick` takes, within 20 s.
async fn wait_for<T>(
    rx: &mut mpsc::Receiver<UiCommand>,
    mut pick: impl FnMut(NotesUpdate) -> Option<T>,
) -> T {
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            if let Some(UiCommand::Notes(update)) = rx.recv().await {
                if let Some(found) = pick(update) {
                    return found;
                }
            }
        }
    })
    .await
    .expect("the update")
}

fn sync_state(update: NotesUpdate) -> Option<RootSync> {
    match update {
        NotesUpdate::Sync(sync) if sync.state != SyncStatus::Linking => Some(sync),
        _ => None,
    }
}

/// A running service over a temp folder, its cloud the stub, opened.
async fn opened(
    stub: &StubCloud,
) -> (
    tempfile::TempDir,
    NotesHandle,
    mpsc::Receiver<UiCommand>,
    RootView,
) {
    let dir = tempfile::tempdir().unwrap();
    let mut paths = paths(dir.path(), TextcatSource::None);
    paths.cloud_url = stub.url().to_owned();
    let (tx, mut rx) = mpsc::channel(100);
    let handle = NotesHandle::start(paths, None, tx).unwrap();
    handle.send(NotesRequest::Open);
    let roots = wait_for(&mut rx, |update| match update {
        NotesUpdate::SetRoots(roots) => Some(roots),
        _ => None,
    })
    .await;
    (dir, handle, rx, roots[0].clone())
}

#[tokio::test]
async fn a_root_switched_on_links_its_library_by_name_and_syncs() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let (_dir, handle, mut rx, root) = opened(&stub).await;
    std::fs::write(root.dir.join("hello.md"), "hello from aura").unwrap();
    handle.set_sign_in(Some(TOKEN.into()));
    handle.send(NotesRequest::SetSync {
        root: root.id.clone(),
        library: None,
    });
    let synced = wait_for(&mut rx, sync_state).await;
    assert!(
        matches!(synced.state, SyncStatus::Synced { .. }),
        "{synced:?}"
    );
    assert_eq!(synced.library.as_deref(), Some(root.name.as_str()));
    let library = stub.library_named(&root.name).expect("made by name");
    let sent = stub.file(&library, "hello.md").expect("sent");
    assert_eq!(sent, b"hello from aura");
    assert!(
        stub.state().devices.iter().all(Option::is_some),
        "every call names the device"
    );
    handle.send(NotesRequest::StopSync(root.id.clone()));
    let off = wait_for(&mut rx, sync_state).await;
    assert_eq!(off.state, SyncStatus::Off);
    handle.stop();
}

#[tokio::test]
async fn a_refused_sign_in_shows_signed_out() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let (_dir, handle, mut rx, root) = opened(&stub).await;
    handle.set_sign_in(Some("expired".into()));
    handle.send(NotesRequest::SetSync {
        root: root.id.clone(),
        library: Some("Work".into()),
    });
    let refused = wait_for(&mut rx, sync_state).await;
    assert_eq!(refused.state, SyncStatus::SignedOut);
    handle.stop();
}

#[tokio::test]
async fn without_a_sign_in_nothing_is_sent() {
    let stub = StubCloud::start(TOKEN).unwrap();
    let (_dir, handle, mut rx, root) = opened(&stub).await;
    handle.send(NotesRequest::SetSync {
        root: root.id.clone(),
        library: None,
    });
    let waiting = wait_for(&mut rx, sync_state).await;
    assert_eq!(waiting.state, SyncStatus::SignedOut);
    assert!(stub.state().calls.is_empty());
    handle.stop();
}
