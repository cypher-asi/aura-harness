//! The ARCHIVE section at the bottom of a channel's MEMBERS: the members
//! archived once their task was done. A click shows an archived member's
//! chat and none lands on its header, and a member archived while its
//! chat is on screen keeps it there.

use super::channel_member_chat::{app_in_channel_with_events, switch_request};
use super::*;
use crate::events::AgentSummary;

/// Member `id`, coded `code`, archived once its task was done.
fn archived(id: &str, code: &str) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        code: Some(code.to_string()),
        name: format!("{code}: Done"),
        title: Some(format!("The task of {id}")),
        ..AgentSummary::default()
    }
}

/// [`app_in_channel_with_events`] on the coordinator, with `old` then
/// `new` archived: MEMBERS is the ACTIVE header, `co`, `re` and its
/// subagent `sb`, then the ARCHIVED header at index 3. `old` (4) and
/// `new` (5) show once that section is opened.
fn app_with_archive() -> (tempfile::TempDir, App, mpsc::Receiver<UiEvent>) {
    let (dir, mut app, mut rx) = app_in_channel_with_events("co");
    let mut channels = app.channels().to_vec();
    channels[0].archived_members = vec![archived("old", "RE2"), archived("new", "RE5")];
    app.process_command(UiCommand::SetChannels(channels));
    switch_request(&mut rx);
    (dir, app, rx)
}

#[test]
fn test_archived_members_come_after_the_members_under_their_header() {
    let (_dir, app, _rx) = app_with_archive();
    let active = app.channel_active_header();
    assert_eq!(app.shown_channel_members(), [active, 0, 1, 2, 3]);
    assert!(!app.channel_archive_open(), "ARCHIVED starts folded");
    assert_eq!(app.channel_archive_header(), Some(3));
    assert!(
        app.channel_member_at(3).is_none(),
        "the header is no member"
    );
    let id = |index: usize| app.channel_member_at(index).map(|m| m.id.clone());
    assert_eq!(id(2).as_deref(), Some("sb"));
    assert_eq!(id(4).as_deref(), Some("old"));
    assert_eq!(id(5).as_deref(), Some("new"), "the newest last");
}

#[test]
fn test_an_archived_members_chat_keeps_the_channel_and_it_has_nothing_to_fold() {
    let (_dir, mut app, mut rx) = app_with_archive();
    app.select_channel_member(9);
    assert_eq!(app.selected_channel_member(), 5, "clamped to the last");

    app.open_channel_member(5);
    assert_eq!(switch_request(&mut rx).as_deref(), Some("new"));
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("new"));
    assert!(app.channel_open(), "its chat keeps the channel open");
    app.toggle_channel_member(5);
    assert_eq!(app.selected_channel_member(), 5);
    app.toggle_members_section(true);
    let active = app.channel_active_header();
    let shown = app.shown_channel_members();
    let day = shown[5];
    assert_eq!(shown, [active, 0, 1, 2, 3, day, 4, 5]);
    assert_eq!(
        app.channel_archive_day_at(day),
        Some(None),
        "archived at no known time: one Earlier heading"
    );
    assert!(
        app.channel_member_at(day).is_none(),
        "a heading is no member"
    );
}

#[test]
fn test_archived_members_are_grouped_by_day_newest_first_and_each_day_folds() {
    let (_dir, mut app, _rx) = app_with_archive();
    let day_ms = 86_400_000;
    let mut channels = app.channels().to_vec();
    channels[0].archived_members[0].archived_at_ms = Some(10 * day_ms);
    channels[0].archived_members[1].archived_at_ms = Some(20 * day_ms);
    app.process_command(UiCommand::SetChannels(channels));
    app.toggle_members_section(true);
    let shown = app.shown_channel_members();
    let (newer, older) = (shown[5], shown[7]);
    assert_eq!(shown[4..], [3, newer, 5, older, 4], "the newest day first");
    assert_ne!(
        app.channel_archive_day_at(newer),
        app.channel_archive_day_at(older)
    );

    app.set_channel_member_rows_area(Rect::new(81, 5, 28, 30));
    // ACTIVE on row 5, `co`, `re`, `sb` two rows each, ARCHIVED on row
    // 12, then the newer day's heading on row 13.
    app.click_channel_member(85, 13);
    assert_eq!(app.shown_channel_members()[4..], [3, newer, older, 4]);
    app.click_channel_member(85, 13);
    assert_eq!(app.shown_channel_members()[4..], [3, newer, 5, older, 4]);
}

#[test]
fn test_clicking_a_header_folds_its_section_and_an_archived_member_opens() {
    let (_dir, mut app, mut rx) = app_with_archive();
    // From row 5: ACTIVE, then `co`, `re`, `sb` on two rows each, then
    // the ARCHIVED header on row 12. Opening it puts its day's heading on
    // row 13 and `old` on row 14.
    app.set_channel_member_rows_area(Rect::new(81, 5, 28, 16));
    app.click_channel_member(85, 5);
    assert!(!app.channel_active_open());
    assert_eq!(switch_request(&mut rx), None, "a header is no member");
    app.click_channel_member(85, 5);
    assert!(app.channel_active_open());
    app.click_channel_member(85, 12);
    assert!(app.channel_archive_open());
    app.click_channel_member(85, 13);
    assert_eq!(
        switch_request(&mut rx),
        None,
        "a day's heading is no member"
    );
    app.click_channel_member(85, 13);
    app.click_channel_member(85, 14);
    assert_eq!(switch_request(&mut rx).as_deref(), Some("old"));
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("old"));
    assert_eq!(app.selected_channel_member(), 4);
}

#[test]
fn test_a_member_archived_with_its_chat_on_screen_keeps_it_there() {
    let (_dir, mut app, mut rx) = app_in_channel_with_events("co");
    app.open_channel_member(1);
    assert_eq!(switch_request(&mut rx).as_deref(), Some("re"));

    // Its task is done: it moves to ARCHIVE, its subagent with it.
    let mut channels = app.channels().to_vec();
    let done = channels[0].members.remove(1);
    channels[0].members.retain(|member| member.id != "sb");
    channels[0].archived_members.push(done);
    app.process_command(UiCommand::SetChannels(channels));
    assert_eq!(app.active_agent_id(), "re");
    assert_eq!(switch_request(&mut rx), None, "its chat stays on screen");
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("re"));
    assert!(app.channel_open());
    assert_eq!(
        app.channel_member_at(app.selected_channel_member())
            .map(|m| m.id.as_str()),
        Some("re"),
        "the highlight follows it"
    );
}

#[test]
fn test_a_click_on_archived_leaves_the_rows_above_it_where_they_were() {
    let (_dir, mut app, _rx) = app_in_channel_with_events("co");
    let mut channels = app.channels().to_vec();
    channels[0].archived_members = (0..12)
        .map(|n| archived(&format!("a{n}"), &format!("RE{n}")))
        .collect();
    app.process_command(UiCommand::SetChannels(channels));
    // The last archived member is highlighted, its chat seen before, with
    // ARCHIVED folded over it: MEMBERS shows from its top.
    app.select_channel_member(15);
    assert_eq!(app.selected_channel_member(), 15);
    let header = app.channel_archive_header().expect("an ARCHIVED header");
    app.set_channel_member_rows_area(Rect::new(81, 5, 28, 8));
    assert_eq!(app.sync_channel_members_scroll(4), 0);

    // ACTIVE on row 5, `co`, `re`, `sb` two rows each, ARCHIVED on 12.
    app.click_channel_member(85, 12);
    assert!(app.channel_archive_open());
    assert_eq!(app.sync_channel_members_scroll(4), 0, "opening scrolled");
    assert_eq!(app.channel_member_row_at(85, 12), Some(header));
    app.click_channel_member(85, 12);
    assert!(!app.channel_archive_open());
    assert_eq!(app.sync_channel_members_scroll(4), 0, "closing scrolled");

    // Moving the highlight follows it again.
    app.toggle_members_section(true);
    app.select_channel_member(14);
    assert!(
        app.sync_channel_members_scroll(4) > 0,
        "the highlight shows"
    );
}
