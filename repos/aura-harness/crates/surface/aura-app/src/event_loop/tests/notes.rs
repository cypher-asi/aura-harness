//! Notes through the event loop: a request reaches the Notes service and
//! its answers come back to the UI as `UiCommand::Notes`; a sidekick
//! chat's turn edits its note end to end.

use super::*;
use aura_core_notes::{apply_edits, NotePath, NoteRef};
use aura_ui::events::{ChangeSource, NotesRequest, NotesUpdate};
use std::time::Duration;

/// The first Notes update `pick` takes, skipping the rest.
async fn until<T>(
    commands: &mut mpsc::Receiver<UiCommand>,
    pick: impl Fn(NotesUpdate) -> Option<T>,
) -> T {
    let wait = async {
        loop {
            let command = commands.recv().await.expect("the UI channel is open");
            if let UiCommand::Notes(update) = command {
                if let Some(found) = pick(update) {
                    return found;
                }
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(20), wait)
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
    let roots = until(&mut commands, |u| match u {
        NotesUpdate::SetRoots(roots) => Some(roots),
        _ => None,
    })
    .await;
    assert_eq!(roots.len(), 1, "the default root");
    assert!(roots[0].dir.is_dir());
}

/// Notes opened on its default root holding `list.md`, the note open
/// with its edit switch on: the root and the note.
async fn list_note(
    state: &mut LoopState<'_>,
    links: &mpsc::Sender<crate::event_loop::auth::LinkOutcome>,
    commands: &mut mpsc::Receiver<UiCommand>,
) -> (aura_ui::events::RootView, NoteRef) {
    handle_ui_event(state, UiEvent::Notes(NotesRequest::Open), links).await;
    let root = until(commands, |u| match u {
        NotesUpdate::SetRoots(roots) => roots.into_iter().next(),
        _ => None,
    })
    .await;
    std::fs::write(root.dir.join("list.md"), "- a\n- b\n").unwrap();
    let note = NoteRef::new(root.id.clone(), NotePath::new("list.md").unwrap());
    let open = NotesRequest::OpenNote(note.clone());
    handle_ui_event(state, UiEvent::Notes(open), links).await;
    let on = NotesRequest::SetEditSwitch {
        note: note.clone(),
        on: true,
    };
    handle_ui_event(state, UiEvent::Notes(on), links).await;
    (root, note)
}

#[tokio::test]
async fn a_sidekick_chat_edits_its_note_as_one_change() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let (root, note) = list_note(&mut state, &links, &mut commands).await;
    let chat = UiEvent::Notes(NotesRequest::NewChat(note));
    handle_ui_event(&mut state, chat, &links).await;
    let agent = until(&mut commands, |u| match u {
        NotesUpdate::ChatStarted { agent, .. } => Some(agent),
        _ => None,
    })
    .await;
    let agent = AgentId::from_hex(&agent).unwrap();

    handle_ui_event(
        &mut state,
        message(agent, "notes: tidy the list", true),
        &links,
    )
    .await;
    let edits = until(&mut commands, |u| match u {
        NotesUpdate::Changed {
            edits,
            by: ChangeSource::Sidekick,
            ..
        } => Some(edits),
        _ => None,
    })
    .await;
    assert_eq!(apply_edits("- a\n- b\n", &edits).unwrap(), "- a\n- B\n");
    next_done(&mut done).await;
    handle_ui_event(&mut state, UiEvent::Notes(NotesRequest::Flush), &links).await;
    until(&mut commands, |u| {
        matches!(u, NotesUpdate::Saved(_)).then_some(())
    })
    .await;
    assert_eq!(
        std::fs::read_to_string(root.dir.join("list.md")).unwrap(),
        "- a\n- B\n"
    );
}
