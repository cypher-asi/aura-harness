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
    let UiEvent::ChannelProject(crate::events::ChannelProjectEvent::ProbeCheckout {
        folder,
        generation,
    }) = rx.try_recv().unwrap()
    else {
        panic!("expected a probe of the chosen project");
    };
    app.process_command(UiCommand::Channel(
        crate::events::ChannelCommand::CheckoutProbed {
            generation,
            folder,
            root: None,
        },
    ));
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
fn detected_checkout_is_shown_and_submitted_without_a_url() {
    use crate::events::ChannelCommand;

    let (mut app, mut rx) = app_with_channel();
    app.process_command(alpha_and_beta());
    app.start_new_channel();
    type_keys(&mut app, "nested");
    for _ in 0..3 {
        app.handle_key(key(KeyCode::Tab));
    }
    app.handle_key(key(KeyCode::Right));
    let UiEvent::ChannelProject(crate::events::ChannelProjectEvent::ProbeCheckout {
        folder,
        generation,
    }) = rx.try_recv().unwrap()
    else {
        panic!("expected a probe of the chosen project");
    };
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert!(
        rx.try_recv().is_err(),
        "must not submit before the probe replies"
    );
    assert!(drawn_text(&mut app).contains("Checking folder"));
    app.process_command(UiCommand::Channel(ChannelCommand::CheckoutProbed {
        generation,
        folder,
        root: Some("/work".into()),
    }));
    let text = drawn_text(&mut app);
    assert!(text.contains("Detected checkout"), "{text}");
    assert!(text.contains("/work"), "{text}");
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    assert!(matches!(rx.try_recv(), Ok(UiEvent::CreateChannel {
        project_id: Some(id), repo: ChannelRepoSetup::Existing { url: None }, ..
    }) if id == "p1"));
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

#[test]
fn checkout_probe_rejects_late_replies_after_reselecting_the_same_folder() {
    use super::channel_form::checkout_probe;
    use crate::events::ChannelCommand;
    let (mut app, mut rx) = app_with_channel();
    app.process_command(alpha_and_beta());
    app.start_new_channel();
    for _ in 0..3 {
        app.handle_key(key(KeyCode::Tab));
    }
    app.handle_key(key(KeyCode::Right));
    let (first, folder) = checkout_probe(&mut rx);
    let reply = |generation| {
        UiCommand::Channel(ChannelCommand::CheckoutProbed {
            generation,
            folder: folder.clone(),
            root: Some(folder.clone()),
        })
    };
    app.process_command(reply(first));
    assert_eq!(
        app.channel_form().unwrap().detected_checkout.as_ref(),
        Some(&folder)
    );
    app.handle_key(key(KeyCode::Left));
    assert!(app.channel_form().unwrap().detected_checkout.is_none());
    app.handle_key(key(KeyCode::Right));
    let (second, picked) = checkout_probe(&mut rx);
    assert_eq!(picked, folder);
    assert_ne!(first, second);
    app.process_command(reply(first));
    assert!(app.channel_form().unwrap().detected_checkout.is_none());
    app.process_command(UiCommand::Channel(ChannelCommand::CheckoutProbed {
        generation: second,
        folder: folder.join("other"),
        root: Some(folder.clone()),
    }));
    assert!(app.channel_form().unwrap().detected_checkout.is_none());
    app.process_command(reply(second));
    assert_eq!(
        app.channel_form().unwrap().detected_checkout.as_ref(),
        Some(&folder)
    );
}
