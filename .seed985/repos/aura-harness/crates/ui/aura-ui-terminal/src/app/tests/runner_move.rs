//! Moving a channel's merges to the cloud while one lands here: the
//! user picks whether to stop it or let it finish first.

use super::channel_member_chat::app_in_channel_with_events;
use super::*;

#[test]
fn moving_to_the_cloud_mid_merge_asks_whether_to_stop_the_merge() {
    let (_dir, mut app, mut rx) = app_in_channel_with_events("co");
    let id = app.open_channel().unwrap().id.clone();
    let running = crate::events::MergeEntryView {
        id: "q21".to_string(),
        branch: "aura/landing".to_string(),
        state: crate::events::MergeStateView::Running,
        ..crate::events::MergeEntryView::default()
    };
    let queue = crate::events::MergeQueueView {
        entries: vec![running],
        ..crate::events::MergeQueueView::default()
    };
    app.process_command(UiCommand::Channel(
        crate::events::ChannelCommand::SetMergeQueue {
            channel_id: id.clone(),
            queue,
        },
    ));
    let key = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);

    for (answer, stops) in [('y', true), ('n', false)] {
        app.handle_command("/runner cloud");
        assert!(rx.try_recv().is_err(), "nothing is asked before the answer");
        let toast = app.notifications.current().map(|(text, _)| text.clone());
        assert!(
            toast.is_some_and(|text| text.contains("q21 (aura/landing) is landing")
                && text.contains("Press y to stop it")),
            "the prompt names the merge landing here"
        );
        app.handle_key(key(answer));
        assert!(
            matches!(rx.try_recv(), Ok(UiEvent::SwitchMergeRunner { channel_id, requested: Some(true), stop_running }) if channel_id == id && stop_running == stops)
        );
    }
    assert!(app.input().is_empty(), "the answers are not typed");

    app.handle_command("/runner local");
    assert!(
        matches!(
            rx.try_recv(),
            Ok(UiEvent::SwitchMergeRunner {
                requested: Some(false),
                stop_running: false,
                ..
            })
        ),
        "a move here asks nothing"
    );
}
