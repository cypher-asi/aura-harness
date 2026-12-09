//! Notes through the event loop: a request reaches the Notes service and
//! its answers come back to the UI as `UiCommand::Notes`.

use super::*;
use aura_ui::events::{NotesRequest, NotesUpdate};
use std::time::Duration;

/// The next Notes update the UI is sent.
async fn next_update(commands: &mut mpsc::Receiver<UiCommand>) -> NotesUpdate {
    let wait = async {
        loop {
            if let UiCommand::Notes(update) = commands.recv().await.expect("the UI channel is open")
            {
                return update;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .expect("a notes update")
}

#[tokio::test]
async fn opening_notes_lists_its_roots() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    handle_ui_event(&mut state, UiEvent::Notes(NotesRequest::Open), &links).await;
    let NotesUpdate::SetRoots(roots) = next_update(&mut commands).await else {
        panic!("the roots come first");
    };
    assert_eq!(roots.len(), 1, "the default root");
    assert!(roots[0].dir.is_dir());
}
