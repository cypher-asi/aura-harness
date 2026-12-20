use super::*;
use crate::events::{AttachmentData, AttachmentKind};
use aura_core_types::attachments::{MAX_ATTACHMENTS, MAX_IMAGE_BYTES};

// ========================================================================
// Attached files: the + button, Alt+A, /attach and the attach prompt
// ========================================================================

fn write(dir: &std::path::Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn alt_a_and_a_bare_attach_ask_the_frontend_for_files() {
    let mut app = App::new();
    app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::ALT));
    assert!(app.take_attach_request());
    assert!(!app.take_attach_request(), "once");
    assert!(app.input().is_empty(), "Alt+A types nothing");

    type_keys(&mut app, "/attach");
    app.handle_key(KeyEvent::from(KeyCode::Enter));
    assert!(app.take_attach_request());
}

#[test]
fn clicking_the_plus_asks_for_files() {
    let mut app = App::new();
    app.set_input_attach_area(Some(ratatui::layout::Rect::new(3, 20, 1, 1)));
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 3,
        row: 20,
        modifiers: KeyModifiers::NONE,
    });
    assert!(app.take_attach_request());
}

#[test]
fn a_failed_picker_warns_and_asks_for_a_path_instead() {
    let mut app = App::new();
    type_keys(&mut app, "read ");
    app.attach_picker_failed("no portal");
    let (warning, _) = app.notification().expect("a warning");
    assert!(
        warning.contains("no portal") && warning.contains("path"),
        "{warning}"
    );
    assert_eq!(app.state(), AppState::AttachPath);
    assert!(app.input().is_empty(), "the draft is set aside");
    app.handle_key(KeyEvent::from(KeyCode::Esc));
    assert_eq!(app.input(), "read ");
}

#[test]
fn the_attach_prompt_attaches_a_path_and_gives_the_draft_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "my notes.md", b"# notes");
    let mut app = App::new();
    type_keys(&mut app, "read ");
    app.ask_attach_path();
    assert_eq!(app.state(), AppState::AttachPath);
    assert!(app.input().is_empty(), "the draft is set aside");
    type_keys(&mut app, &format!("'{}'", path.display()));
    app.handle_key(KeyEvent::from(KeyCode::Enter));

    assert_eq!(app.state(), AppState::Idle);
    assert_eq!(app.input(), "read [file 1] ");
    assert_eq!(app.attached_count(), 1);

    app.ask_attach_path();
    type_keys(&mut app, "anything");
    app.handle_key(KeyEvent::from(KeyCode::Esc));
    assert_eq!(app.input(), "read [file 1] ", "Esc gives the draft back");
    assert_eq!(app.state(), AppState::Idle);
}

#[test]
fn attach_with_a_path_attaches_at_once_and_an_image_file_is_an_image() {
    let dir = tempfile::tempdir().unwrap();
    let png = write(dir.path(), "shot.png", b"\x89PNG\r\n\x1a\nimage");
    let mut app = App::new();
    type_keys(&mut app, &format!("/attach {}", png.display()));
    app.handle_key(KeyEvent::from(KeyCode::Enter));
    assert_eq!(app.input(), "[image 1] ");
    assert_eq!(app.attached_images(), 1);
}

#[test]
fn the_remove_button_takes_an_attachment_off() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new();
    type_keys(&mut app, "see ");
    app.attach_paths(&[
        write(dir.path(), "a.txt", b"a"),
        write(dir.path(), "b.txt", b"b"),
    ]);
    assert_eq!(app.input(), "see [file 1] [file 2] ");
    assert_eq!(
        app.pending_file_chips()
            .iter()
            .map(|(_, label, caption)| (*label, caption.as_str()))
            .collect::<Vec<_>>(),
        [
            (1, "[file 1] a.txt \u{b7} 1 B"),
            (2, "[file 2] b.txt \u{b7} 1 B")
        ]
    );
    app.set_pending_remove_areas(vec![(
        ratatui::layout::Rect::new(10, 30, 1, 1),
        AttachmentKind::File,
        1,
    )]);
    assert!(app.remove_attachment_at(10, 30));
    assert_eq!(app.input(), "see [file 2] ");
    assert_eq!(app.attached_count(), 1);
    assert!(
        !app.remove_attachment(AttachmentKind::File, 1),
        "already gone"
    );
}

#[test]
fn a_file_of_any_size_attaches_by_its_path_without_being_read() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, mut rx) = mpsc::channel(8);
    let mut app = App::new().with_event_sender(tx);
    // 12 MiB: over the 10 MiB limit there used to be. A sparse file, so
    // the test writes nothing; reading it whole would still cost 12 MiB.
    let big = dir.path().join("big.iso");
    let size = 12 * 1024 * 1024;
    std::fs::File::create(&big).unwrap().set_len(size).unwrap();

    assert_eq!(app.attach_paths(std::slice::from_ref(&big)), 1);

    let (notice, _) = app.notification().unwrap();
    assert_eq!(notice, "Attached 1 file");
    assert_eq!(app.input(), "[file 1] ");
    assert_eq!(
        app.pending_file_chips()[0].2,
        "[file 1] big.iso \u{b7} 12 MiB"
    );
    app.handle_key(KeyEvent::from(KeyCode::Enter));
    let Ok(UiEvent::UserMessage { attachments, .. }) = rx.try_recv() else {
        panic!("the message is sent");
    };
    let [file] = attachments.as_slice() else {
        panic!("one attachment: {attachments:?}");
    };
    assert_eq!(file.kind, AttachmentKind::File);
    assert_eq!(file.bytes(), size);
    assert_eq!(
        file.data,
        AttachmentData::File {
            path: big,
            bytes: size
        },
        "its path, not its bytes"
    );
}

#[test]
fn an_image_too_large_for_the_model_is_attached_as_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new();
    let mut huge = b"\x89PNG\r\n\x1a\n".to_vec();
    huge.resize(usize::try_from(MAX_IMAGE_BYTES).unwrap() + 1, 0);
    let path = write(dir.path(), "poster.png", &huge);

    app.attach_path(&path).unwrap();

    assert_eq!(app.input(), "[file 1] ", "a file, not an image");
    assert_eq!(app.attached_images(), 0);
    let (kind, _, caption) = app.pending_file_chips().remove(0);
    assert_eq!(kind, AttachmentKind::File);
    assert!(caption.contains("poster.png"), "{caption}");
}

#[test]
fn too_many_files_or_no_file_are_refused_with_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = App::new();
    let small = write(dir.path(), "s.txt", b"x");
    for _ in 0..MAX_ATTACHMENTS {
        app.attach_path(&small).unwrap();
    }
    let problem = app.attach_path(&small).unwrap_err();
    assert!(problem.contains("at most 10 attachments"), "{problem}");
    assert!(app
        .attach_path(dir.path())
        .unwrap_err()
        .contains("not a file"));
    assert!(app
        .attach_path(&dir.path().join("gone.txt"))
        .unwrap_err()
        .contains("Cannot read"));
}

#[test]
fn a_sent_message_carries_its_files_and_shows_their_chips() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, mut rx) = mpsc::channel(8);
    let mut app = App::new().with_event_sender(tx);
    type_keys(&mut app, "summarize ");
    app.attach_path(&write(dir.path(), "report.pdf", b"%PDF-1.7"))
        .unwrap();
    app.handle_key(KeyEvent::from(KeyCode::Enter));

    let Ok(UiEvent::UserMessage {
        text, attachments, ..
    }) = rx.try_recv()
    else {
        panic!("the message is sent");
    };
    assert_eq!(text.trim_end(), "summarize [file 1]");
    let [file] = attachments.as_slice() else {
        panic!("one attachment: {attachments:?}");
    };
    assert_eq!(file.kind, AttachmentKind::File);
    assert_eq!(file.name, "report.pdf");
    assert_eq!(file.media_type, "application/pdf");
    assert_eq!(
        file.data.as_bytes().map(|bytes| &bytes[..]),
        Some(&b"%PDF-1.7"[..])
    );
    let sent = app.messages.back().unwrap();
    assert_eq!(
        sent.files(),
        ["[file 1] report.pdf \u{b7} 8 B \u{b7} sending\u{2026}"]
    );
}

#[test]
fn a_reloaded_message_shows_its_attachments() {
    use crate::events::{AttachmentView, MessageData, MessageRole};
    let mut app = App::new();
    let mut data = MessageData::new(MessageRole::User, "see [file 1]");
    data.attachments = vec![AttachmentView {
        upload_id: None,
        kind: AttachmentKind::File,
        name: "a.pdf".into(),
        media_type: "application/pdf".into(),
        bytes: 2048,
        label: 1,
        workspace_path: ".aura/uploads/1-abcdef/a.pdf".into(),
        local_path: None,
        preview: None,
        state: aura_ui::events::UploadState::Stored,
    }];
    app.process_command(UiCommand::LoadConversation(vec![data]));
    let shown = app.messages.back().unwrap();
    assert_eq!(shown.files(), ["[file 1] a.pdf \u{b7} 2 KB"]);
}
