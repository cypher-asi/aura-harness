//! Messages that carry a file by its path, of any size: staged off the
//! event loop, with what the user sends next waiting behind them.
use super::*;
use crate::event_loop::uploads::staging::{arrived, Staged};
use aura_ui::events::{Attachment, AttachmentData, AttachmentKind};

/// A message to `agent_id` carrying the file at `path` by its path, as
/// the UI attaches a file too large to read.
fn message_with_file(agent_id: AgentId, text: &str, path: &std::path::Path) -> UiEvent {
    let bytes = std::fs::metadata(path).map_or(0, |meta| meta.len());
    UiEvent::UserMessage {
        agent_id: agent_id.to_hex(),
        text: text.to_string(),
        shown: true,
        attachments: vec![Attachment {
            kind: AttachmentKind::File,
            name: "data set.bin".to_string(),
            media_type: "application/octet-stream".to_string(),
            data: AttachmentData::File {
                path: path.to_path_buf(),
                bytes,
            },
            label: 1,
        }],
    }
}

/// The next staging to end.
async fn next_staged(staged: &mut mpsc::UnboundedReceiver<Staged>) -> Staged {
    tokio::time::timeout(Duration::from_secs(10), staged.recv())
        .await
        .expect("the staging did not end")
        .expect("the staging channel closed")
}

#[tokio::test]
async fn a_file_by_its_path_is_staged_off_the_loop_and_later_messages_wait_their_turn() {
    let (fixture, _commands) = fixture();
    local_uploads(&fixture.hub);
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let staging = &fixture.hub.loop_work.staging;
    let mut staged = staging.take().expect("the stagings' ends");
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("source.bin");
    let contents: Vec<u8> = (0..300_000)
        .map(|i| u8::try_from(i % 251).unwrap())
        .collect();
    std::fs::write(&path, &contents).unwrap();

    let event = message_with_file(first, "read [file 1]", &path);
    handle_ui_event(&mut state, event, &links).await;
    assert!(staging.is_busy(first));
    assert!(
        !state.hub.is_running(first),
        "no turn before its file is stored"
    );
    // What the user sends next keeps its place behind the file.
    handle_ui_event(&mut state, message(first, "and then this", false), &links).await;
    assert!(!state.hub.is_running(first));
    assert!(state.queued.is_empty());

    let ended = next_staged(&mut staged).await;
    arrived(&mut state, ended).await;
    assert!(!staging.is_busy(first), "nothing is in flight any more");
    assert!(state.hub.is_running(first), "the message's turn started");
    assert_eq!(state.queued.len(first), 1, "the next one waits its turn");

    for _ in 0..2 {
        let finished = next_done(&mut done).await;
        handle_work_done(&mut state, finished).await;
    }
    let texts = user_texts(&state, first);
    assert!(
        texts[0].starts_with("read [file 1]\n\nAttached files (in your workspace):\n")
            && texts[0].contains("- [file 1] data set.bin, 293 KB: .aura/uploads/"),
        "{}",
        texts[0]
    );
    assert_eq!(texts[1], "and then this", "in the order they were sent");
    let placed = texts[0].rsplit(": ").next().expect("the path");
    let workspace = state.idle[&first].kernel.agent_workspace();
    assert!(
        std::fs::read(workspace.join(placed)).unwrap() == contents,
        "the file reached the agent intact"
    );
}

#[tokio::test]
async fn a_file_that_cannot_be_stored_says_so_and_does_not_hold_up_what_waits_behind_it() {
    let (fixture, mut commands) = fixture();
    local_uploads(&fixture.hub);
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let first = fixture.first;
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let staging = &fixture.hub.loop_work.staging;
    let mut staged = staging.take().expect("the stagings' ends");
    let gone = TempDir::new().unwrap().path().join("gone.bin");

    let event = message_with_file(first, "read [file 1]", &gone);
    handle_ui_event(&mut state, event, &links).await;
    handle_ui_event(&mut state, message(first, "never mind", true), &links).await;
    let ended = next_staged(&mut staged).await;
    arrived(&mut state, ended).await;

    let warned = drain(&mut commands).into_iter().any(|(_, command)| {
        matches!(command, UiCommand::ShowWarning(text)
            if text.starts_with("Message not sent") && text.contains("gone.bin"))
    });
    assert!(warned, "the chat says the message was not sent, and why");
    assert!(!staging.is_busy(first));
    let finished = next_done(&mut done).await;
    handle_work_done(&mut state, finished).await;
    assert_eq!(user_texts(&state, first), ["never mind"]);
}
