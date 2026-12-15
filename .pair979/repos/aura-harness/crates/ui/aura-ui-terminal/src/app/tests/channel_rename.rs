use super::channel_form::form_focus;
use super::*;
use crate::events::{ChannelCommand, ChannelSummary};

// ========================================================================
// Renaming a channel: its edit form and a slug the session refuses
// ========================================================================

/// The session refuses `slug` for an edit of `#zode` for `reason`.
fn refuse(app: &mut App, slug: &str, reason: &str) {
    app.process_command(UiCommand::Channel(ChannelCommand::SlugRefused {
        channel_id: "c1".to_string(),
        slug: slug.to_string(),
        reason: reason.to_string(),
    }));
}

/// Open `#zode`'s edit form, add ` 2` to its title and `-x` to its slug,
/// and send it.
fn send_rename(app: &mut App, rx: &mut mpsc::Receiver<UiEvent>) {
    app.start_edit_channel("c1");
    type_keys(app, " 2");
    app.handle_key(key(KeyCode::BackTab));
    type_keys(app, "-x");
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::UpdateChannel { slug, title, .. })
            if slug == "zode-x" && title == "Zode release 2"
    ));
    assert_eq!(app.state(), AppState::Idle, "sending closes the form");
}

#[test]
fn test_a_refused_slug_reopens_the_edit_on_it_with_the_reason() {
    use super::super::channel_form::ChannelField;
    let (mut app, mut rx) = app_with_projects_channel();
    send_rename(&mut app, &mut rx);
    refuse(&mut app, "zode-x", "taken by #grid");

    let form = app.channel_form().expect("the edit opens again");
    assert!(form.edits("c1"));
    assert_eq!(form.text(ChannelField::Slug), "zode-x");
    assert_eq!(form.text(ChannelField::Title), "Zode release 2", "kept");
    assert_eq!(form_focus(&app), Some(ChannelField::Slug));
    let text = drawn_text(&mut app);
    assert!(text.contains("taken by #grid"), "{text}");

    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert!(rx.try_recv().is_err(), "the refused slug is not sent again");
    type_keys(&mut app, "y");
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::UpdateChannel { slug, .. }) if slug == "zode-xy"
    ));
}

#[test]
fn test_a_refused_slug_with_no_edit_kept_shows_a_notice() {
    let (mut app, _rx) = app_with_projects_channel();
    refuse(&mut app, "grid", "taken by #grid");
    assert!(app.channel_form().is_none());
    assert!(
        app.notifications
            .current()
            .is_some_and(|(text, _)| text == "taken by #grid"),
        "{:?}",
        app.notifications.current()
    );
}

#[test]
fn test_the_edit_form_refuses_another_listed_channels_slug() {
    use super::super::channel_form::{taken_reason, ChannelField};
    let (mut app, mut rx) = app_with_channel();
    let grid = ChannelSummary {
        id: "c2".to_string(),
        slug: "grid".to_string(),
        ..zode("aa")
    };
    app.process_command(UiCommand::SetChannels(vec![zode("aa"), grid]));
    app.start_edit_channel("c1");
    app.handle_key(key(KeyCode::BackTab));
    assert_eq!(form_focus(&app), Some(ChannelField::Slug));
    app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    type_keys(&mut app, "grid");
    let form = app.channel_form().expect("open");
    assert_eq!(form.text(ChannelField::Slug), "grid");
    assert_eq!(form.slug_refusal(), Some(taken_reason("grid")));
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert!(rx.try_recv().is_err(), "nothing sent");
    assert_eq!(app.state(), AppState::Form);
}
