//! Subagents on a channel's MEMBERS side tab: shown under their member
//! by default, as PROJECTS shows spawns, folded and opened by a click on
//! the marker, with the highlight kept on its member as they come and go.

use super::*;

/// `#zode` open on MEMBERS: `co`, then `re` with subagents `s1` (which
/// has `s2`) and `s3`, then `ux`. Nothing folded.
fn folding_app() -> App {
    let mut app = App::new();
    let all = [
        ("co", 0),
        ("re", 0),
        ("s1", 1),
        ("s2", 2),
        ("s3", 1),
        ("ux", 0),
    ];
    set_members(&mut app, &all);
    app.open_channel_by_id("c1");
    app
}

/// `#zode` with `members`, each an id and its depth, as the hub sends it
/// when subagents start or finish.
fn set_members(app: &mut App, members: &[(&str, usize)]) {
    use crate::events::{AgentSummary, ChannelSummary};
    let member = |&(id, depth): &(&str, usize)| AgentSummary {
        id: id.to_string(),
        name: id.to_string(),
        depth,
        ..AgentSummary::default()
    };
    app.process_command(UiCommand::SetChannels(vec![ChannelSummary {
        id: "c1".to_string(),
        slug: "zode".to_string(),
        coordinator_id: "co".to_string(),
        members: members.iter().map(member).collect(),
        ..ChannelSummary::default()
    }]));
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

const ALL: [&str; 6] = ["co", "re", "s1", "s2", "s3", "ux"];

#[test]
fn test_subagents_start_shown_under_their_member() {
    let app = folding_app();
    assert_eq!(shown(&app), ALL);
    assert_eq!(app.channel_member_fold(1), Some(false));
    assert_eq!(app.channel_member_fold(0), None, "no subagents to fold");
    assert_eq!(highlighted(&app), "co");
}

#[test]
fn test_a_member_folds_and_opens_over_every_level_under_it() {
    let mut app = folding_app();
    app.toggle_channel_member(1);
    assert_eq!(shown(&app), ["co", "re", "ux"]);
    app.toggle_channel_member(1);
    assert_eq!(shown(&app), ALL, "it opens again");

    app.toggle_channel_member(2);
    assert_eq!(shown(&app), ["co", "re", "s1", "s3", "ux"]);
    app.toggle_channel_member(2);
    assert_eq!(shown(&app), ALL);
    app.toggle_channel_member(0);
    assert_eq!(shown(&app).len(), 6, "no subagents to fold");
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
fn test_highlighting_a_hidden_member_from_elsewhere_opens_the_members_above_it() {
    let mut app = folding_app();
    app.toggle_channel_member(2);
    app.toggle_channel_member(1);
    assert_eq!(shown(&app), ["co", "re", "ux"]);
    // As its task in TASKS, or opening its chat, does.
    app.select_channel_member(3);
    assert_eq!(highlighted(&app), "s2");
    assert_eq!(shown(&app), ALL);
}

#[test]
fn test_a_click_on_the_marker_folds_and_one_on_the_name_opens_the_chat() {
    let (tx, mut rx) = mpsc::channel(64);
    let mut app = folding_app();
    app.link.event_tx = Some(tx);
    // ACTIVE on row 5, `co` on 6 and 7, `re` on 8 and 9.
    app.set_channel_member_rows_area(Rect::new(81, 5, 28, 14));
    app.click_channel_member(82, 8);
    assert_eq!(shown(&app), ["co", "re", "ux"]);
    // Its status row is not the marker: it opens the member.
    app.click_channel_member(82, 9);
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("re"));
    app.click_channel_member(82, 8);
    assert_eq!(shown(&app), ALL);
    // A member without subagents has no marker: the click opens it,
    // `ux` below `re`'s three subagents.
    let mut asked = None;
    app.click_channel_member(82, 16);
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
    assert_eq!(shown(&app), ["co", "re", "ux"], "it stays folded");
}

#[test]
fn test_the_highlight_stays_on_its_member_as_subagents_come_and_go() {
    let mut app = App::new();
    set_members(&mut app, &[("co", 0), ("re", 0), ("ux", 0)]);
    app.open_channel_by_id("c1");
    app.select_channel_member(2);
    assert_eq!(highlighted(&app), "ux");
    // `re` starts two subagents: they show under it, above `ux`.
    set_members(
        &mut app,
        &[("co", 0), ("re", 0), ("s1", 1), ("s3", 1), ("ux", 0)],
    );
    assert_eq!(shown(&app), ["co", "re", "s1", "s3", "ux"]);
    assert_eq!(highlighted(&app), "ux");
    // They finish and the hub drops them.
    set_members(&mut app, &[("co", 0), ("re", 0), ("ux", 0)]);
    assert_eq!(shown(&app), ["co", "re", "ux"]);
    assert_eq!(highlighted(&app), "ux");
    assert_eq!(app.channel_member_fold(1), None, "nothing left to fold");
}

#[test]
fn test_a_highlighted_subagent_that_finishes_hands_the_highlight_to_its_member() {
    let mut app = folding_app();
    app.select_channel_member(3);
    assert_eq!(highlighted(&app), "s2");
    set_members(&mut app, &[("co", 0), ("re", 0), ("s1", 1), ("ux", 0)]);
    assert_eq!(highlighted(&app), "s1", "the member that spawned it");
    set_members(&mut app, &[("co", 0), ("re", 0), ("ux", 0)]);
    assert_eq!(highlighted(&app), "re");
}
