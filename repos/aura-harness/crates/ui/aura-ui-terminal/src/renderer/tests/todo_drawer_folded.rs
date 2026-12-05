//! A folded to-do drawer is its header alone, as the open drawer reads
//! it: no preview of the item in progress follows the count, and no
//! empty row or stray rule sits between it and its bottom border. That
//! holds in a channel's chat and a member's, in a terminal and at the
//! desktop's list pitch with its icons hosted.

use super::channels::channels_app;
use super::*;
use crate::app::ListPitch;
use crate::events::{TodoState, UiCommand};

/// The item in progress, as the user's screenshot had it.
const CURRENT: &str = "Chat views (channel + member panel): gap below the last message";
/// The item waiting after it.
const NEXT: &str = "Check the member panel";

/// The front ends the drawer is drawn for.
#[derive(Debug, Clone, Copy)]
enum FrontEnd {
    Terminal,
    Desktop,
}

/// `#zode` open with a list in progress for `agent`, on screen, drawn
/// for `front_end`.
fn app_with_list(agent: &str, front_end: FrontEnd) -> crate::App {
    let mut app = channels_app();
    if let FrontEnd::Desktop = front_end {
        app.set_host_icons(true);
        app.set_list_pitch(ListPitch { cell: 18, gap: 9 });
    }
    app.process_command(UiCommand::SetActiveAgent(agent.to_string()));
    app.process_command(UiCommand::ForAgent {
        agent_id: agent.to_string(),
        command: Box::new(UiCommand::SetTodos(vec![
            todo(CURRENT, TodoState::InProgress),
            todo(NEXT, TodoState::Pending),
        ])),
    });
    app
}

/// The drawer's header row: its label with its count.
fn header_at(rows: &[String]) -> Option<usize> {
    rows.iter()
        .rposition(|row| row.contains("TO-DO") && row.contains("2 active"))
}

/// The header row with its fold glyphs blanked, and the icons a front
/// end hosts (private-use characters) with them, so open and folded
/// compare equal when they read the same.
fn without_fold_glyphs(row: &str) -> String {
    row.chars()
        .map(|c| match c {
            '▾' | '▸' | '—' | '+' | '\u{F0000}'..='\u{10FFFF}' => ' ',
            other => other,
        })
        .collect()
}

/// Draw `app` open, then folded, and check both.
fn check(mut app: crate::App, case: &str) {
    let open = render_rows_sized(&mut app, 160, 40);
    let screen = open.join("\n");
    let header = header_at(&open).unwrap_or_else(|| panic!("{case}: no drawer:\n{screen}"));
    assert!(
        !open[header].contains(CURRENT),
        "{case}: the open header has no item: {screen}"
    );
    let item = open
        .iter()
        .position(|row| row.contains("Chat views (channel + member panel)"))
        .unwrap_or_else(|| panic!("{case}: no item in progress:\n{screen}"));
    assert!(
        item > header,
        "{case}: the item sits under its header: {screen}"
    );

    app.toggle_todo_drawer();
    assert!(app.todo_drawer_folded());
    let folded = render_rows_sized(&mut app, 160, 40);
    let screen = folded.join("\n");
    let at = header_at(&folded).unwrap_or_else(|| panic!("{case}: no folded drawer:\n{screen}"));
    assert!(
        !screen.contains("Chat views") && !screen.contains(NEXT),
        "{case}: no preview while folded:\n{screen}"
    );
    assert!(
        folded[at + 1].contains('├'),
        "{case}: the bottom border right under the header: {screen}"
    );
    assert!(
        folded[at - 1].contains('├'),
        "{case}: the chat's border right over the header: {screen}"
    );
    assert_eq!(
        without_fold_glyphs(&folded[at]),
        without_fold_glyphs(&open[header]),
        "{case}: the folded header reads as the open one"
    );
}

#[test]
fn a_folded_drawer_shows_no_preview_in_a_channel_or_a_members_chat() {
    for front_end in [FrontEnd::Terminal, FrontEnd::Desktop] {
        let channel = app_with_list("co", front_end);
        assert!(channel.member_chat().is_none());
        check(channel, &format!("channel, {front_end:?}"));

        let member = app_with_list("wk", front_end);
        assert!(member.member_chat().is_some(), "the worker's own chat");
        check(member, &format!("member, {front_end:?}"));
    }
}
