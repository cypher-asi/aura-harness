use super::*;

#[test]
fn test_copy_notice_sits_then_expires() {
    let mut app = App::new();
    app.notify_copied(4, &Ok(()));
    assert_eq!(
        app.notification(),
        Some(&("Copied 4 characters".to_string(), NotificationType::Success))
    );

    app.notifications.settle();
    assert!(app.notification().is_some());

    let (_, until) = app.notifications.shown.as_mut().unwrap();
    *until = std::time::Instant::now() - std::time::Duration::from_millis(1);
    app.tick();
    assert!(app.notification().is_none());
}

#[test]
fn test_keypress_clears_copy_notice() {
    let mut app = App::new();
    app.notify_copied(1, &Ok(()));
    app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::empty()));
    assert!(app.notification().is_none());
}

#[test]
fn the_copy_notice_counts_characters_with_thousands_separators() {
    let cases = [
        (None, 1, "Copied 1 character"),
        (None, 999, "Copied 999 characters"),
        (None, 1_000, "Copied 1,000 characters"),
        (None, 12_345, "Copied 12,345 characters"),
        (None, 1_234_567, "Copied 1,234,567 characters"),
        (
            Some("the code"),
            1_234,
            "Copied the code (1,234 characters)",
        ),
    ];
    for (what, chars, want) in cases {
        let mut app = App::new();
        app.select.copy_label = what.map(str::to_string);
        app.notify_copied(chars, &Ok(()));
        assert_eq!(
            app.notification().map(|(text, _)| text.as_str()),
            Some(want),
            "{chars}"
        );
    }
}

#[test]
fn copied_chat_text_keeps_its_numbers_as_the_chat_shows_them() {
    let mut app = App::new();
    let shown = "1000 files in PR #738 (q1270), port 8080, 2024, `let n = 12345;`";
    app.copy_chat_text(shown.to_string());
    let buffer = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 10, 2));
    assert_eq!(app.take_copy_text(&buffer).as_deref(), Some(shown));
}

#[test]
fn test_notification_expires_and_a_new_one_starts_its_own_timer() {
    let mut app = App::new();
    app.notifications
        .show(Some(("first".to_string(), NotificationType::Warning)));
    app.notifications.settle();
    let (_, until) = app.notifications.shown.as_mut().unwrap();
    *until = std::time::Instant::now() - std::time::Duration::from_millis(1);

    app.notifications
        .show(Some(("second".to_string(), NotificationType::Error)));
    app.tick();
    assert_eq!(app.notification().unwrap().0, "second");
    app.notifications.settle();
    let (_, until) = app.notifications.shown.as_ref().unwrap();
    assert!(*until > std::time::Instant::now() + std::time::Duration::from_secs(5));

    let (_, until) = app.notifications.shown.as_mut().unwrap();
    *until = std::time::Instant::now() - std::time::Duration::from_millis(1);
    app.tick();
    assert!(app.notification().is_none());
}

#[test]
fn queued_notices_hold_the_band_open_until_the_last_one_leaves() {
    let mut app = App::new();
    app.notifications
        .show(Some(("first".to_string(), NotificationType::Warning)));
    app.notifications.settle();
    app.notifications
        .show(Some(("second".to_string(), NotificationType::Error)));
    assert_eq!(
        app.notification().unwrap().0,
        "second",
        "the app says the newest"
    );
    assert_eq!(
        app.notifications.visible().map(|(text, _)| text.as_str()),
        Some("first"),
        "while the band shows the first until its turn is up"
    );

    app.notifications.shown.as_mut().unwrap().1 =
        std::time::Instant::now() - std::time::Duration::from_millis(1);
    app.tick();
    assert_eq!(app.notification().unwrap().0, "second");

    app.notifications.settle();
    app.notifications.shown.as_mut().unwrap().1 =
        std::time::Instant::now() - std::time::Duration::from_millis(1);
    app.tick();
    assert!(app.notification().is_none());
    assert!(
        app.notifications.animating(),
        "the border stays up while the last notice fades"
    );
    app.notifications.rewind(std::time::Duration::from_secs(1));
    app.tick();
    app.notifications.rewind(std::time::Duration::from_secs(1));
    app.tick();
    assert!(
        !app.notifications.animating(),
        "the border is down once the fade and the close have finished"
    );
}

#[test]
fn a_notice_posted_as_the_last_one_fades_out_is_up_next() {
    let mut app = App::new();
    app.notifications
        .show(Some(("first".to_string(), NotificationType::Warning)));
    app.notifications.settle();
    app.notifications.show(None);
    assert!(app.notification().is_none());
    assert!(app.notifications.animating());
    app.notifications
        .show(Some(("second".to_string(), NotificationType::Success)));
    assert_eq!(app.notification().unwrap().0, "second");
    assert!(
        app.notifications.box_shown(),
        "the first one's box finishes fading out first"
    );
}

#[test]
fn the_rows_under_the_notice_take_no_hover_press_or_menu() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.txt"] {
        std::fs::write(dir.path().join(name), "").unwrap();
    }
    let mut app = App::new();
    app.process_command(UiCommand::SetSandboxRoot(dir.path().to_path_buf()));
    app.set_panel_areas(PanelAreas {
        sandbox: Some(Rect::new(80, 9, 30, 12)),
        ..PanelAreas::default()
    });
    app.set_sandbox_rows_area(Rect::new(81, 11, 28, 8), 0);
    app.set_notice_area(Some(Rect::new(80, 15, 30, 6)));

    app.handle_mouse(mouse(MouseEventKind::Moved, 85, 12));
    assert_eq!(app.hover(), Some(HoverTarget::SandboxRow(1)));
    app.handle_mouse(mouse(MouseEventKind::Moved, 85, 16));
    assert_eq!(app.hover(), None, "row 5 is under the notice");
    assert!(app.panel_target_at(85, 16).is_none());

    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 85, 16));
    app.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 85, 16));
    assert_eq!(app.sandbox.selected(), 0, "the press stops at the notice");
    assert!(!app.panel_menu(85, 16), "so does a right click");

    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 85, 12));
    app.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 85, 12));
    assert_eq!(
        app.sandbox.selected(),
        1,
        "a row above it still takes a press"
    );
}
