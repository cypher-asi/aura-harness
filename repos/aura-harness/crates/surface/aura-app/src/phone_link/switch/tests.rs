//! The switch: where each start begins, the user turning the link on and
//! off through the events tee, and the choice kept across restarts.

use super::super::{link, tee_events, Shared};
use super::*;
use aura_ui::UiEvent;
use std::sync::Arc;

/// A switch over `dir`, the receiver its link watches, and the UI's
/// commands (whose sender is returned, to keep them open).
fn switch_in(
    dir: &Path,
    env: Option<&str>,
) -> (
    Switch,
    watch::Receiver<bool>,
    mpsc::Sender<UiCommand>,
    mpsc::Receiver<UiCommand>,
) {
    let (to_ui, ui) = mpsc::channel(8);
    let (switch, switched) = Switch::new(dir, env.map(str::to_string), to_ui.downgrade());
    (switch, switched, to_ui, ui)
}

fn told(ui: &mut mpsc::Receiver<UiCommand>) -> Vec<bool> {
    std::iter::from_fn(|| ui.try_recv().ok())
        .filter_map(|command| match command {
            UiCommand::SetPhoneLink(on) => Some(on),
            _ => None,
        })
        .collect()
}

#[test]
fn the_variable_decides_the_start_when_set_else_the_saved_choice_else_off() {
    let cases = [
        (None, None, false),
        (None, Some("on\n"), true),
        (None, Some("off\n"), false),
        (None, Some("garbage"), false),
        (Some("1"), None, true),
        (Some("1"), Some("off"), true),
        (Some("0"), Some("on"), false),
        (Some("  "), Some("on"), true),
    ];
    for (env, saved, on) in cases {
        assert_eq!(starting_state(env, saved), on, "{env:?} {saved:?}");
    }
}

#[tokio::test]
async fn a_first_start_is_off_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let (switch, switched, _to_ui, mut ui) = switch_in(dir.path(), None);
    switch.start().await;
    assert!(!*switched.borrow());
    assert_eq!(told(&mut ui), [false]);
}

#[tokio::test]
async fn the_user_turns_it_on_and_off_and_the_session_never_sees_it() {
    let dir = tempfile::tempdir().unwrap();
    let (switch, mut switched, _to_ui, mut ui) = switch_in(dir.path(), None);
    let (from_ui, ui_events) = mpsc::channel(8);
    let (to_session, mut session) = mpsc::channel(8);
    let tee = tokio::spawn(tee_events(ui_events, to_session, Shared::default(), switch));
    let saved = || std::fs::read_to_string(dir.path().join(SETTING_FILE)).unwrap();

    from_ui.send(UiEvent::SetPhoneLink(true)).await.unwrap();
    switched.changed().await.unwrap();
    assert!(*switched.borrow_and_update());
    from_ui
        .send(UiEvent::Approve("r1".to_string()))
        .await
        .unwrap();
    assert!(matches!(session.recv().await, Some(UiEvent::Approve(_))));
    assert_eq!(saved().trim(), "on");
    assert_eq!(told(&mut ui), [true]);

    from_ui.send(UiEvent::SetPhoneLink(false)).await.unwrap();
    switched.changed().await.unwrap();
    assert!(!*switched.borrow());
    drop(from_ui);
    tee.await.unwrap();
    assert_eq!(saved().trim(), "off");
    assert_eq!(told(&mut ui), [false]);
    assert!(session.recv().await.is_none(), "only the approval passed");
}

#[tokio::test]
async fn the_choice_is_kept_for_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let (switch, _switched, _to_ui, _ui) = switch_in(dir.path(), None);
    switch.set(true).await;
    drop(switch);

    let (next, switched, _to_ui, mut ui) = switch_in(dir.path(), None);
    next.start().await;
    assert!(*switched.borrow(), "on again after a restart");
    assert_eq!(told(&mut ui), [true]);

    let (overridden, switched, _to_ui, _ui) = switch_in(dir.path(), Some("off"));
    overridden.start().await;
    assert!(
        !*switched.borrow(),
        "the variable wins over the saved choice"
    );
}

#[tokio::test]
async fn a_switch_that_is_never_turned_on_never_reaches_aura_api() {
    let dir = tempfile::tempdir().unwrap();
    let (switch, switched, to_ui, _ui) = switch_in(dir.path(), None);
    let (events, _session) = mpsc::channel(8);
    let link = link::Link {
        projection: Arc::new(std::sync::Mutex::new(super::super::Projection::default())),
        events: events.downgrade(),
        to_ui: to_ui.downgrade(),
        data_dir: dir.path().to_path_buf(),
    };
    let task = tokio::spawn(link::run(link, switched));
    switch.start().await;
    drop(switch);
    task.await.unwrap();
    assert!(
        !dir.path().join("phone-link-device").exists(),
        "no device id was made: the link never opened"
    );
}
