//! The to-do drawer never hides an active row without saying so: the
//! rows on screen and the header's `+N more` add up to its `N active`,
//! merges landing included, and the items waiting on the user are not
//! the ones left out for rows that move on their own.

use super::channel_queue::{entry, send_queue, zode_queue};
use super::channels::channels_app;
use super::*;
use crate::events::{
    MergeEntryView, MergeQueueView, MergeStateView, TodoState, TodoView, UiCommand,
};
use crossterm::event::{MouseButton, MouseEventKind};

/// What the items waiting on the user are about.
const WAITING: [&str; 4] = [
    "Pay the bill",
    "Sign the form",
    "Rotate the key",
    "Grant access",
];
/// The item in progress.
const CURRENT: &str = "Fix the drawer";
/// The merges landing, as their rows read.
const LANDING: [&str; 2] = ["(q1069)", "(q1070)"];

fn item(content: &str, state: TodoState) -> TodoView {
    TodoView {
        id: None,
        content: content.to_string(),
        state,
        assignee: None,
        task: None,
        blocked_by: None,
        ready: false,
        proof: None,
    }
}

/// `#zode`'s queue with two merges of its own still landing.
fn landing_queue() -> MergeQueueView {
    let ours = |id: &str, branch: &str, state| MergeEntryView {
        channel: Some("c1".to_string()),
        ..entry(id, branch, state)
    };
    MergeQueueView {
        entries: vec![
            ours("q1070", "feat/tokens", MergeStateView::Queued),
            ours("q1069", "feat/lexer", MergeStateView::Running),
        ],
        live: Vec::new(),
        ..zode_queue()
    }
}

/// The coordinator's chat of the screenshot: two items waiting on the
/// user, the one in progress, two more waiting, and `finished` items
/// done, with two merges landing: seven active.
fn drawer_app(finished: usize) -> crate::App {
    let mut app = channels_app();
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    let waiting = |what: &str| {
        item(
            &TodoView::needs_you_content(what, "approve it"),
            TodoState::Pending,
        )
    };
    let mut todos = vec![
        waiting(WAITING[0]),
        waiting(WAITING[1]),
        item(CURRENT, TodoState::InProgress),
        waiting(WAITING[2]),
        waiting(WAITING[3]),
    ];
    todos.extend((0..finished).map(|i| item(&format!("Old step {i}"), TodoState::Cancelled)));
    app.process_command(UiCommand::ForAgent {
        agent_id: "co".to_string(),
        command: Box::new(UiCommand::SetTodos(todos)),
    });
    send_queue(&mut app, landing_queue());
    app
}

/// The drawer's header row on `rows`, by its count.
fn header_at(rows: &[String]) -> Option<usize> {
    rows.iter().position(|row| row.contains("1 active"))
}

/// The `N` of the header's `+N more`, 0 without one.
fn more_of(row: &str) -> usize {
    row.split('+')
        .skip(1)
        .find_map(|rest| {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            rest[digits.len()..]
                .starts_with(" more")
                .then(|| digits.parse().ok())
                .flatten()
        })
        .unwrap_or(0)
}

/// The drawer's rows: from its header to the input's.
fn drawer_rows(rows: &[String]) -> &[String] {
    let header = header_at(rows).expect("the drawer's header");
    let input = rows[header..]
        .iter()
        .position(|row| row.contains("│ +  "))
        .map_or(rows.len(), |at| header + at);
    &rows[header..input]
}

/// Which of the active rows are on screen in the drawer.
fn shown(rows: &[String]) -> Vec<&'static str> {
    let drawer = drawer_rows(rows);
    WAITING
        .iter()
        .chain([CURRENT].iter())
        .chain(LANDING.iter())
        .copied()
        .filter(|needle| drawer.iter().skip(1).any(|row| row.contains(needle)))
        .collect()
}

fn click_on(app: &mut crate::App, rows: &[String], needle: &str) {
    let y = rows
        .iter()
        .position(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?} in:\n{}", rows.join("\n")));
    let x = rows[y]
        .find(needle)
        .map_or(0, |at| rows[y][..at].chars().count());
    let at = (u16::try_from(x).unwrap(), u16::try_from(y).unwrap());
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
}

#[test]
fn the_rows_on_screen_and_the_more_count_add_up_to_the_open_count() {
    for finished in [0, 3] {
        let mut app = drawer_app(finished);
        for height in 16..=44 {
            let rows = render_rows_sized(&mut app, 160, height);
            let Some(header) = header_at(&rows) else {
                continue;
            };
            let shown = shown(&rows);
            let more = more_of(&rows[header]);
            let screen = rows.join("\n");
            assert_eq!(shown.len() + more, 7, "height {height}:\n{screen}");
            assert!(shown.contains(&CURRENT), "height {height}:\n{screen}");
            // A merge moves on its own: it shows only once every item
            // waiting on the user does.
            let merges = LANDING.iter().any(|m| shown.contains(m));
            let waiting = WAITING.iter().all(|w| shown.contains(w));
            assert!(waiting || !merges, "height {height}:\n{screen}");
        }
    }
}

#[test]
fn at_full_height_the_items_waiting_on_the_user_show_and_the_merges_are_counted() {
    let mut app = drawer_app(0);
    let rows = render_rows_sized(&mut app, 160, 44);
    let screen = rows.join("\n");
    let header = header_at(&rows).expect("header");
    let mut expected: Vec<&str> = WAITING.to_vec();
    expected.push(CURRENT);
    assert_eq!(shown(&rows), expected, "{screen}");
    assert!(rows[header].contains("+2 more"), "{screen}");

    // `+2 more` brings the merges it counted into view.
    click_on(&mut app, &rows, "+2 more");
    let rows = render_rows_sized(&mut app, 160, 44);
    let screen = rows.join("\n");
    let shown = shown(&rows);
    assert!(LANDING.iter().all(|m| shown.contains(m)), "{screen}");
    assert!(
        rows[header_at(&rows).expect("header")].contains("less"),
        "{screen}"
    );
}

#[test]
fn an_opened_history_counts_the_open_rows_above_and_more_brings_them_back() {
    let mut app = drawer_app(30);
    assert!(app.toggle_todo_history());
    let rows = render_rows_sized(&mut app, 160, 44);
    let screen = rows.join("\n");
    let header = header_at(&rows).expect("header");
    let shown_now = shown(&rows);
    let more = more_of(&rows[header]);
    assert!(more > 0, "{screen}");
    assert_eq!(shown_now.len() + more, 7, "{screen}");
    assert!(!shown_now.contains(&WAITING[0]), "{screen}");

    click_on(&mut app, &rows, &format!("+{more} more"));
    let rows = render_rows_sized(&mut app, 160, 44);
    let screen = rows.join("\n");
    assert!(
        shown(&rows).contains(&WAITING[0]),
        "the first left out: {screen}"
    );
}
