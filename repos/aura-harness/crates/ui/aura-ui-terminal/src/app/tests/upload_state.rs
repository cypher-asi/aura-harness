use super::*;
use crate::events::{AttachmentKind, AttachmentView, UploadOutcome, UploadState};
use aura_core_types::attachments::UploadId;

// ========================================================================
// Attachments of sent messages: pending, stored or failed, and the
// remove buttons of the ATTACHED strip
// ========================================================================

fn write(dir: &std::path::Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

/// An app that sent `text` with a file `name` of `bytes` attached.
fn send_with_file(app: &mut App, dir: &std::path::Path, text: &str, name: &str) {
    type_keys(app, text);
    app.attach_path(&write(dir, name, b"data")).unwrap();
    app.handle_key(KeyEvent::from(KeyCode::Enter));
}

/// The view of `name` as the app stored it, under upload `id`.
fn stored(name: &str, label: usize, id: &str) -> AttachmentView {
    AttachmentView {
        upload_id: Some(UploadId::parse(id).unwrap()),
        kind: AttachmentKind::File,
        name: name.to_string(),
        media_type: "text/plain".to_string(),
        bytes: 4,
        label,
        workspace_path: format!(".aura/uploads/{id}/{name}"),
        local_path: Some(format!("/data/uploads/{id}/{name}").into()),
        preview: None,
        state: UploadState::Stored,
    }
}

fn states(app: &App) -> Vec<Vec<UploadState>> {
    app.messages
        .iter()
        .map(|m| m.attachments().iter().map(|v| v.state.clone()).collect())
        .filter(|states: &Vec<UploadState>| !states.is_empty())
        .collect()
}

#[test]
fn a_sent_file_is_pending_until_it_is_stored() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new();
    send_with_file(&mut app, dir.path(), "read ", "notes.txt");
    let sent = app.messages.back().unwrap();
    assert_eq!(
        sent.files(),
        ["[file 1] notes.txt \u{b7} 4 B \u{b7} sending\u{2026}"]
    );
    assert_eq!(states(&app), [[UploadState::Pending]]);

    app.process_command(UiCommand::Uploads(UploadOutcome::Stored(vec![stored(
        "notes.txt",
        1,
        "1-abcdef",
    )])));

    let sent = app.messages.back().unwrap();
    assert_eq!(sent.files(), ["[file 1] notes.txt \u{b7} 4 B"]);
    let [view] = sent.attachments() else {
        panic!("one attachment");
    };
    assert_eq!(view.state, UploadState::Stored);
    assert_eq!(view.upload_id.as_ref().unwrap().as_str(), "1-abcdef");
    assert!(
        view.local_path.is_some(),
        "a click can show it in its folder"
    );
}

#[test]
fn a_failed_upload_says_so_on_its_chip() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new();
    send_with_file(&mut app, dir.path(), "read ", "notes.txt");
    let sent = app.messages.back().unwrap().attachments().to_vec();

    app.process_command(UiCommand::Uploads(UploadOutcome::Failed {
        attachments: sent,
        reason: "disk full".to_string(),
    }));

    let message = app.messages.back().unwrap();
    assert_eq!(
        message.files(),
        ["[file 1] notes.txt \u{b7} 4 B \u{b7} failed"]
    );
    assert_eq!(
        states(&app),
        [[UploadState::Failed("disk full".to_string())]]
    );
}

#[test]
fn word_of_an_upload_settles_the_oldest_message_still_sending() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new();
    send_with_file(&mut app, dir.path(), "one ", "a.txt");
    app.chat_state = AppState::Idle;
    send_with_file(&mut app, dir.path(), "two ", "b.txt");
    assert_eq!(states(&app).len(), 2);

    app.process_command(UiCommand::Uploads(UploadOutcome::Stored(vec![stored(
        "a.txt", 1, "1-aaaaaa",
    )])));
    assert_eq!(
        states(&app),
        [[UploadState::Stored], [UploadState::Pending]],
        "the first one sent is stored first"
    );
    app.process_command(UiCommand::Uploads(UploadOutcome::Stored(vec![stored(
        "b.txt", 1, "2-bbbbbb",
    )])));
    assert_eq!(states(&app), [[UploadState::Stored], [UploadState::Stored]]);
    let names: Vec<_> = app
        .messages
        .iter()
        .flat_map(|m| m.attachments().iter().map(|v| v.name.clone()))
        .collect();
    assert_eq!(names, ["a.txt", "b.txt"]);
}

#[test]
fn word_for_no_message_still_sending_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new();
    send_with_file(&mut app, dir.path(), "one ", "a.txt");
    let before = app.messages.back().unwrap().version();
    app.process_command(UiCommand::Uploads(UploadOutcome::Stored(vec![
        stored("a.txt", 1, "1-aaaaaa"),
        stored("b.txt", 2, "1-aaaaaa"),
    ])));
    assert_eq!(
        app.messages.back().unwrap().version(),
        before,
        "two is not one"
    );
    assert_eq!(states(&app), [[UploadState::Pending]]);
}

#[test]
fn a_message_queued_for_a_busy_agent_shows_its_files_as_they_stand() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new();
    app.chat_state = AppState::Processing;
    send_with_file(&mut app, dir.path(), "later ", "a.txt");
    assert!(states(&app).is_empty(), "not shown while queued");

    app.process_command(UiCommand::Uploads(UploadOutcome::Stored(vec![stored(
        "a.txt", 1, "1-aaaaaa",
    )])));
    app.process_command(UiCommand::TurnStarted {
        prompt: Some(aura_ui::events::ShownPrompt::user(
            "later [file 1] ".to_string(),
        )),
    });

    let shown = app.messages.back().unwrap();
    assert_eq!(shown.files(), ["[file 1] a.txt \u{b7} 4 B"]);
    assert_eq!(states(&app), [[UploadState::Stored]]);
}

#[test]
fn the_remove_button_under_the_pointer_is_lit() {
    let mut app = App::new();
    let button = ratatui::layout::Rect::new(10, 30, 1, 1);
    app.set_pending_remove_areas(vec![(button, AttachmentKind::File, 2)]);
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        column: 10,
        row: 30,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(
        app.hover(),
        Some(HoverTarget::RemoveAttachment(AttachmentKind::File, 2))
    );
}

#[test]
fn the_plus_under_the_pointer_is_lit() {
    let mut app = App::new();
    app.set_input_attach_area(Some(ratatui::layout::Rect::new(3, 20, 1, 1)));
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        column: 3,
        row: 20,
        modifiers: KeyModifiers::NONE,
    });
    assert_eq!(app.hover(), Some(HoverTarget::AttachButton));
}
