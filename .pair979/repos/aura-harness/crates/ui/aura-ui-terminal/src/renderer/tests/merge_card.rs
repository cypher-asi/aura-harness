//! The hover card of a merge: the pointer on an entry's title in QUEUE,
//! or on a landed merge's name in HISTORY, underlines it and opens the
//! member card's popup left of the panel, with the todos the merge
//! delivers, its commits and its facts. It closes when the pointer
//! leaves the title, and a click on the title opens the entry as its row
//! does.

use super::channel_queue::{entry, queue_app, queued_at, send_queue, zode_queue, TALL};
use super::member_card::for_agent;
use super::*;
use crate::app::{PaneTab, SidePanelTab};
use crate::events::{
    EntryCommitView, EntryTodoView, MergeEntryView, MergeQueueView, MergeStateView, TodoProof,
    TodoState, TodoView, UiCommand,
};
use crate::wall_clock::local_rfc3339;
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;

const WIDTH: u16 = 160;

/// `#zode`'s queue with its landed `docs/readme` carrying a PR, three
/// commits, a runner and the todo its push linked.
fn queue() -> MergeQueueView {
    let mut queue = zode_queue();
    queue.entries[2] = MergeEntryView {
        started_at: Some(local_rfc3339(2024, 11, 27, (20, 35, 0))),
        finished_at: Some(local_rfc3339(2024, 11, 27, (20, 44, 0))),
        merged: Some("c9827ec7".into()),
        pr: Some("https://github.com/o/r/pull/844".into()),
        tested_on: Some("aura-queue-8ca31cee".into()),
        commits: ["Write the readme", "Link the docs", "Fix a typo"]
            .iter()
            .enumerate()
            .map(|(n, subject)| EntryCommitView {
                sha: format!("{n}abcdef0"),
                subject: (*subject).to_string(),
            })
            .collect(),
        commit_count: 3,
        todos: vec![EntryTodoView {
            list: "co".into(),
            id: "t1".into(),
            text: "Readme".into(),
        }],
        ..entry("q1", "docs/readme", MergeStateView::Merged)
    };
    queue
}

/// The coordinator's list: `t1` as it reads now, and `t2` shipped with
/// the branch, given to `RE36`.
fn coordinator_todos() -> UiCommand {
    let shipped = TodoView {
        id: Some("t2".into()),
        assignee: Some("RE36".into()),
        proof: Some(TodoProof::Shipped {
            branches: vec!["docs/readme".into()],
        }),
        ..todo("Link the docs from the readme", TodoState::Completed)
    };
    let linked = TodoView {
        id: Some("t1".into()),
        ..todo("Write the project readme", TodoState::InProgress)
    };
    for_agent("co", UiCommand::SetTodos(vec![linked, shipped]))
}

/// QUEUE of `#zode` with [`queue`] and the coordinator's list.
fn app() -> crate::App {
    let mut app = queue_app();
    app.process_command(UiCommand::SetActiveAgent("co".into()));
    app.process_command(coordinator_todos());
    send_queue(&mut app, queue());
    app
}

fn draw(app: &mut crate::App) -> Buffer {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(WIDTH, TALL)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, app, &test_theme()))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// The text left of the side panel on every row: where the card is.
fn left_of_panel(app: &crate::App, buffer: &Buffer) -> String {
    let side = app.areas.sandbox.expect("the channel's panel").x;
    (0..buffer.area.height)
        .map(|y| {
            (0..side)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Where `needle` starts inside the side panel.
fn panel_cell(app: &crate::App, buffer: &Buffer, needle: &str) -> (u16, u16) {
    let side = app.areas.sandbox.expect("the channel's panel").x;
    (0..buffer.area.height)
        .find_map(|y| {
            let row: String = (side..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            let at = row.find(needle)?;
            let x = crate::renderer::display_width(&row[..at]);
            Some((side + u16::try_from(x).ok()?, y))
        })
        .unwrap_or_else(|| panic!("no {needle:?} in the panel"))
}

fn underlined(buffer: &Buffer, (x, y): (u16, u16), width: u16) -> bool {
    (x..x + width).all(|x| buffer[(x, y)].modifier.contains(Modifier::UNDERLINED))
}

#[test]
fn hovering_a_queue_title_underlines_it_and_shows_the_merge_card() {
    let mut app = app();
    let rest = draw(&mut app);
    let title = panel_cell(&app, &rest, "readme");
    assert!(!underlined(&rest, title, 6), "plain at rest");
    assert!(
        !left_of_panel(&app, &rest).contains("Commits"),
        "no card at rest"
    );

    mouse_at(&mut app, MouseEventKind::Moved, title);
    let lit = draw(&mut app);
    assert!(underlined(&lit, title, 6), "the title underlines");
    let card = left_of_panel(&app, &lit);
    for said in [
        "q1 readme",
        "Todos · 2",
        "Write the project readme",
        "Link the docs from the readme",
        "RE36",
        "Commits · 3",
        "0abcdef0 Write the readme",
        "PR       #844",
        "Branch   docs/readme",
        "Owner    RE36",
        "Tested   waited 4 min · ran 9 min",
        "Merge    c9827ec7",
        "Runner   aura-queue-8ca31cee",
    ] {
        assert!(card.contains(said), "{said:?} on the card:\n{card}");
    }
    crate::golden_tests::check_in(
        "popups",
        "renderer.tests.merge_card.hovering_a_queue_title.hovered",
        &lit,
    );

    let row = panel_cell(&app, &lit, "fix/escapes");
    mouse_at(&mut app, MouseEventKind::Moved, row);
    let off = draw(&mut app);
    assert!(
        !left_of_panel(&app, &off).contains("Commits"),
        "gone off the title"
    );
}

#[test]
fn a_click_on_the_title_opens_the_entry_as_its_row_does() {
    let mut app = app();
    let buffer = draw(&mut app);
    let title = panel_cell(&app, &buffer, "readme");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), title);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), title);
    let shown = app.merge_entry_shown().map(|entry| entry.id.as_str());
    assert_eq!(shown, Some("q1"), "the entry over the chat");
    assert!(app.entry_modal_entry().is_none(), "not the details modal");
}

#[test]
fn hovering_a_landed_merge_in_history_shows_the_same_card() {
    let mut app = app();
    app.select_pane_tab(PaneTab::Side(SidePanelTab::ChannelHistory));
    let rest = draw(&mut app);
    let name = panel_cell(&app, &rest, "Landed docs/readme");
    assert!(!underlined(&rest, name, 6), "plain at rest");

    mouse_at(&mut app, MouseEventKind::Moved, name);
    let lit = draw(&mut app);
    let card = left_of_panel(&app, &lit);
    for said in [
        "q1 readme",
        "Commits · 3",
        "PR       #844",
        "Merge    c9827ec7",
    ] {
        assert!(card.contains(said), "{said:?} on the card:\n{card}");
    }
    crate::golden_tests::check_in(
        "popups",
        "renderer.tests.merge_card.hovering_a_landed_merge_in_history.hovered",
        &lit,
    );

    // Past the name, on the row's blank end: the row lights, no card.
    let blank = (name.0 + 30, name.1);
    mouse_at(&mut app, MouseEventKind::Moved, blank);
    let off = draw(&mut app);
    assert!(
        !left_of_panel(&app, &off).contains("Commits"),
        "no card off the name"
    );
}

#[test]
fn a_merge_without_recorded_contents_says_so() {
    let mut app = queue_app();
    let mut bare = zode_queue();
    bare.entries[2].queued_at = queued_at();
    send_queue(&mut app, bare);
    let buffer = draw(&mut app);
    let title = panel_cell(&app, &buffer, "readme");
    mouse_at(&mut app, MouseEventKind::Moved, title);
    let lit = draw(&mut app);
    let card = left_of_panel(&app, &lit);
    assert!(card.contains("No linked todos"), "{card}");
    assert!(card.contains("No commits recorded"), "{card}");
}
