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
