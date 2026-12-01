//! Folding subagents on a channel's MEMBERS side tab: folded by default,
//! opened and folded by a click on the marker, with the highlight kept on
//! a shown member.

use super::*;

/// `#zode` open on MEMBERS: `co`, then `re` with subagents `s1` (which
/// has `s2`) and `s3`, then `ux`. Nothing unfolded.
fn folding_app() -> App {
    use crate::events::{AgentSummary, ChannelSummary};
    let member = |id: &str, depth: usize| AgentSummary {
        id: id.to_string(),
        name: id.to_string(),
        depth,
        ..AgentSummary::default()
    };
    let mut app = App::new();
    app.process_command(UiCommand::SetChannels(vec![ChannelSummary {
        id: "c1".to_string(),
        slug: "zode".to_string(),
        coordinator_id: "co".to_string(),
        members: vec![
            member("co", 0),
            member("re", 0),
            member("s1", 1),
            member("s2", 2),
            member("s3", 1),
            member("ux", 0),
        ],
        ..ChannelSummary::default()
    }]));
    app.open_channel_by_id("c1");
    app
}

/// The ids of the members shown, in order.
fn shown(app: &App) -> Vec<String> {
    let members = &app
        .open_channel()
        .map(|c| c.members.clone())
        .unwrap_or_default();
    app.shown_channel_members()
        .into_iter()
        .filter_map(|i| members.get(i).map(|member| member.id.clone()))
        .collect()
}

/// The id of the highlighted member.
fn highlighted(app: &App) -> String {
    app.open_channel()
        .and_then(|c| c.members.get(app.selected_channel_member()))
        .map(|m| m.id.clone())
        .unwrap_or_default()
}

#[test]
fn test_subagents_start_folded() {
    let app = folding_app();
    assert_eq!(shown(&app), ["co", "re", "ux"]);
    assert_eq!(app.channel_member_fold(1), Some(true));
    assert_eq!(app.channel_member_fold(0), None, "no subagents to fold");
    assert_eq!(highlighted(&app), "co");
}

#[test]
fn test_a_member_opens_and_folds_one_level_at_a_time() {
    let mut app = folding_app();
    app.toggle_channel_member(1);
    assert_eq!(shown(&app), ["co", "re", "s1", "s3", "ux"]);
    app.toggle_channel_member(1);
    assert_eq!(shown(&app), ["co", "re", "ux"], "it folds again");

    app.toggle_channel_member(1);
    app.toggle_channel_member(2);
    assert_eq!(shown(&app), ["co", "re", "s1", "s2", "s3", "ux"]);
    app.toggle_channel_member(2);
    assert_eq!(shown(&app), ["co", "re", "s1", "s3", "ux"]);
    app.toggle_channel_member(0);
    assert_eq!(shown(&app).len(), 5, "no subagents to fold");
}

#[test]
fn test_folding_over_the_highlight_parks_it_on_the_folded_member() {
    let mut app = folding_app();
    app.select_channel_member(4);
    assert_eq!(highlighted(&app), "s3");
    app.toggle_channel_member(1);
    assert_eq!(highlighted(&app), "re");
    assert_eq!(shown(&app), ["co", "re", "ux"]);
}

#[test]
fn test_highlighting_a_hidden_member_from_elsewhere_unfolds_the_members_above_it() {
    let mut app = folding_app();
    // As its task in TASKS, or opening its chat, does.
    app.select_channel_member(3);
    assert_eq!(highlighted(&app), "s2");
    assert_eq!(shown(&app), ["co", "re", "s1", "s2", "s3", "ux"]);
}

#[test]
fn test_a_click_on_the_marker_folds_and_one_on_the_name_opens_the_chat() {
    let (tx, mut rx) = mpsc::channel(64);
    let mut app = folding_app();
    app.link.event_tx = Some(tx);
    // ACTIVE on rows 5 and 6, `co` on 7 and 8, `re` on 9 and 10.
    app.set_channel_member_rows_area(Rect::new(81, 5, 28, 12));
    app.click_channel_member(82, 9);
    assert_eq!(shown(&app), ["co", "re", "s1", "s3", "ux"]);
    // Its status row is not the marker: it opens the member.
    app.click_channel_member(82, 10);
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("re"));
    app.click_channel_member(82, 9);
    assert_eq!(shown(&app), ["co", "re", "ux"]);
    // A member without subagents has no marker: the click opens it.
    let mut asked = None;
    app.click_channel_member(82, 11);
    while let Ok(event) = rx.try_recv() {
        if let UiEvent::FocusAgent(id) | UiEvent::SelectAgent(id) = event {
            asked = Some(id);
        }
    }
    assert_eq!(asked.as_deref(), Some("ux"));
}

#[test]
fn test_a_list_update_keeps_the_highlight_on_a_shown_member() {
    let mut app = folding_app();
    app.select_channel_member(3);
    app.toggle_channel_member(1);
    assert_eq!(highlighted(&app), "re");
    let channels = app.channels().to_vec();
    app.process_command(UiCommand::SetChannels(channels));
    assert_eq!(highlighted(&app), "re");
    assert_eq!(shown(&app), ["co", "re", "ux"]);
}
