//! The new-channel form driven by keys from opening to its event: a
//! folder picked, an existing repo named, agents left in the cloud.

use super::channel_form::form_focus;
use super::*;
use crate::events::ChannelRepoSetup;
use crate::host::PlacementView;

#[test]
fn test_keys_make_a_cloud_channel_on_an_existing_repo() {
    use super::super::channel_form::ChannelField;
    let (mut app, mut rx) = app_with_channel();
    app.process_command(alpha_and_beta());
    app.start_new_channel();
    type_keys(&mut app, "site");
    for _ in 0..3 {
        app.handle_key(key(KeyCode::Tab));
    }
    assert_eq!(form_focus(&app), Some(ChannelField::Project));
    app.handle_key(key(KeyCode::Right));
    app.handle_key(key(KeyCode::Tab));
    assert_eq!(form_focus(&app), Some(ChannelField::Repo));
    app.handle_key(key(KeyCode::Right));
    let text = drawn_text(&mut app);
    assert!(text.contains("‹ Existing repo ›"), "{text}");
    app.handle_key(key(KeyCode::Tab));
    assert_eq!(form_focus(&app), Some(ChannelField::RepoUrl));
    type_keys(&mut app, "acme/site");
    app.handle_key(key(KeyCode::Tab));
    assert_eq!(form_focus(&app), Some(ChannelField::Placement));
    app.handle_key(key(KeyCode::Enter));

    assert_eq!(app.state(), AppState::Idle);
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::CreateChannel {
            slug,
            project_id: Some(project),
            placement: PlacementView::Cloud,
            repo: ChannelRepoSetup::Existing { url: Some(url) },
            ..
        }) if slug == "site" && project == "p1" && url == "https://github.com/acme/site.git"
    ));
    assert!(rx.try_recv().is_err(), "exactly one event");
}

#[test]
fn test_a_slug_whose_repo_is_being_set_up_is_refused() {
    use super::super::channel_form::{taken_reason, ChannelField};
    use crate::events::{ChannelCommand, ChannelSetupView};
    let (mut app, mut rx) = app_with_channel();
    app.process_command(alpha_and_beta());
    app.process_command(UiCommand::Channel(ChannelCommand::RepoSetups(vec![
        ChannelSetupView {
            slug: "site".to_string(),
            folder: "/work/site".to_string(),
        },
    ])));
    app.start_new_channel();
    type_keys(&mut app, "site");
    let form = app.channel_form().expect("open");
    assert_eq!(form.slug_refusal(), Some(taken_reason("site")));
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert!(rx.try_recv().is_err(), "nothing sent");
    assert_eq!(form_focus(&app), Some(ChannelField::Slug));
}
