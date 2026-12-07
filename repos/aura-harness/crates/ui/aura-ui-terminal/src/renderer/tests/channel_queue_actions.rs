//! QUEUE's actions: an entry's (requeue a failed merge; prioritize or
//! cancel a waiting one, and unpark a parked one too; none for a running
//! or merged one) are in its right-click menu, the app's one context
//! menu, never on its row: the pointer only lights the entry, and its
//! code stays where it is. The queue's hold is an icon button on the
//! target's row. Each sends exactly one `QueueAction`, the queue's own
//! with no id, and opens no page. Letters are the input's.

use super::channel_queue::{press, queue_app, queue_app_with_events, send_queue, zode_queue};
use super::channel_queue_head::on_target;
use super::*;
use crate::app::MenuTarget;
use crate::events::{MergeQueueView, MergeStateView, UiEvent};
use crate::Icon;
use crossterm::event::{KeyCode, MouseButton, MouseEventKind};
use tokio::sync::mpsc::Receiver;

/// The words the entry's row once showed for its actions.
const ROW_ACTIONS: [&str; 4] = ["requeue", "let run", "run next", "cancel"];

fn app_with(queue: MergeQueueView) -> (crate::App, Receiver<UiEvent>) {
    let (mut app, rx) = queue_app_with_events();
    send_queue(&mut app, queue);
    (app, rx)
}

fn screen(app: &mut crate::App) -> Vec<String> {
    render_rows_sized(app, 140, 60)
}

/// Where `text` starts on the first row showing it.
fn at(rows: &[String], text: &str) -> (u16, u16) {
    let row = line_with(rows, text);
    let x = u16::try_from(char_column(&rows[row], text)).unwrap_or_default();
    (x, u16::try_from(row).unwrap_or_default())
}

/// What `rx` was sent since it was last read.
fn drain(rx: &mut Receiver<UiEvent>) -> Vec<UiEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

/// The one event `events` holds, as the action and entry id of the
/// `QueueAction` for `#zode` it must be.
fn one_action(events: &[UiEvent], what: &str) -> (String, Option<String>) {
    match events {
        [UiEvent::QueueAction {
            channel_id,
            action,
            id,
        }] if channel_id == "c1" => (action.clone(), id.clone()),
        _ => panic!("{what}: exactly one QueueAction, not {events:?}"),
    }
}

/// Click at `point`: it must send exactly one `QueueAction`.
fn click_at(
    app: &mut crate::App,
    rx: &mut Receiver<UiEvent>,
    point: (u16, u16),
    what: &str,
) -> (String, Option<String>) {
    drain(rx);
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), point);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), point);
    one_action(&drain(rx), what)
}

fn action(name: &str, id: Option<&str>) -> (String, Option<String>) {
    (name.to_string(), id.map(str::to_string))
}

/// `#zode`'s queue with its newest entry waiting and parked, its second
/// failed, its third waiting, and the queue held.
fn waiting_queue() -> MergeQueueView {
    let mut queue = zode_queue();
    queue.entries[0].state = MergeStateView::Queued;
    queue.entries[0].parked = true;
    queue.entries[2].state = MergeStateView::Queued;
    queue.paused = Some("COO2: main is being fixed".to_string());
    queue
}

/// Right-click the entry on branch `branch`, on its third row (its state
/// and timing), so the menu opens under its title; returns the menu's
/// labels in order, empty when none opened. A menu open before closes
/// first, so it covers no entry.
fn right_click(app: &mut crate::App, branch: &str) -> Vec<&'static str> {
    if app.context_menu().is_some() {
        press(app, KeyCode::Esc);
    }
    let rows = screen(app);
    let (x, y) = at(&rows, branch);
    mouse_at(app, MouseEventKind::Down(MouseButton::Right), (x, y + 1));
    menu_labels(app)
}

/// The open menu's labels in order, empty when none is open.
fn menu_labels(app: &crate::App) -> Vec<&'static str> {
    app.context_menu().map_or_else(Vec::new, |menu| {
        let items = menu.items.iter();
        items.map(|&item| app.menu_label(menu, item)).collect()
    })
}

#[test]
fn test_a_lit_entry_keeps_its_code_and_shows_no_actions() {
    let (mut app, _rx) = app_with(waiting_queue());
    for (branch, title) in [
        ("feat/lexer", "lexer"),
        ("fix/escapes", "escapes"),
        ("docs/readme", "readme"),
    ] {
        let (x, y) = at(&screen(&mut app), branch);
        mouse_at(&mut app, MouseEventKind::Moved, (x, y + 1));
        let rows = screen(&mut app);
        let row = &rows[line_with(&rows, title)];
        assert!(row.contains("RE36"), "{title} keeps its code: {row}");
        for word in ROW_ACTIONS {
            assert!(!row.contains(word), "{title} shows no {word}: {row}");
        }
    }
}

#[test]
fn test_each_entry_menu_offers_what_its_state_allows() {
    let (mut app, _rx) = app_with(waiting_queue());
    assert_eq!(
        right_click(&mut app, "feat/lexer"),
        ["Let it run", "Run next", "Cancel"],
        "parked"
    );
    assert_eq!(right_click(&mut app, "fix/escapes"), ["Queue again"]);
    assert_eq!(
        right_click(&mut app, "docs/readme"),
        ["Run next", "Cancel"],
        "waiting"
    );
    assert!(matches!(
        app.context_menu().map(|menu| &menu.target),
        Some(MenuTarget::Merge(id)) if id == "q1"
    ));

    // A merged entry with no PR and an agent the app can't open has
    // nothing to offer, so no menu opens.
    let (mut app, _rx) = app_with(zode_queue());
    assert!(right_click(&mut app, "docs/readme").is_empty());
    assert!(app.context_menu().is_none());
}

#[test]
fn test_the_page_action_uses_only_the_recorded_identity() {
    for (pr, commit, label, request) in [
        (Some("P"), Some("C"), "Open PR page", "aura-github:pr:P"),
        (None, Some("C"), "Open commit page", "aura-github:commit:C"),
        (None, None, "", ""),
    ] {
        let mut queue = zode_queue();
        queue.entries[2].pr = Some("https://github.com/o/r/pull/7".into());
        queue.entries[2].pr_node = pr.map(str::to_string);
        queue.entries[2].commit_node = commit.map(str::to_string);
        let (mut app, mut rx) = app_with(queue);
        let items = right_click(&mut app, "docs/readme");
        if label.is_empty() {
            assert!(items.is_empty());
            continue;
        }
        assert_eq!(items, [label]);
        let point = at(&screen(&mut app), label);
        mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), point);
        mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), point);
        assert_eq!(app.opened_links(), [request]);
        assert!(
            !drain(&mut rx)
                .iter()
                .any(|event| matches!(event, UiEvent::QueueAction { .. })),
            "opening a page must not change the queue"
        );
    }
}

#[test]
fn test_a_menu_item_clicked_or_entered_sends_one_action() {
    let (mut app, mut rx) = app_with(waiting_queue());
    right_click(&mut app, "fix/escapes");
    let rows = screen(&mut app);
    let requeued = click_at(&mut app, &mut rx, at(&rows, "Queue again"), "requeue");
    assert_eq!(requeued, action("requeue", Some("q2")));
    assert!(app.context_menu().is_none(), "the pick closes it");

    right_click(&mut app, "docs/readme");
    drain(&mut rx);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Enter);
    let cancelled = one_action(&drain(&mut rx), "cancel");
    assert_eq!(cancelled, action("cancel", Some("q1")));

    right_click(&mut app, "feat/lexer");
    let rows = screen(&mut app);
    let unparked = click_at(&mut app, &mut rx, at(&rows, "Let it run"), "unpark");
    assert_eq!(unparked, action("unpark", Some("q3")));
    assert!(app.opened_links().is_empty(), "actions open no page");
}

#[test]
fn test_the_entry_stays_lit_under_its_menu() {
    let (mut app, _rx) = app_with(waiting_queue());
    let theme = test_theme();
    let lit = |buffer: &ratatui::buffer::Buffer, title: &str| {
        let y = row_of(buffer, title);
        let x = super::channel_queue::dot_x(buffer, y, title);
        buffer[(x + 3, y)].bg
    };
    let rest = super::channel_queue::queue_buffer(&mut app, &theme);
    let resting = lit(&rest, "escapes");
    right_click(&mut app, "fix/escapes");
    let open = super::channel_queue::queue_buffer(&mut app, &theme);
    assert!(app.context_menu().is_some());
    assert_ne!(lit(&open, "escapes"), resting, "lit by its menu");
    assert_eq!(lit(&open, "lexer"), resting, "the others are not");

    press(&mut app, KeyCode::Esc);
    let closed = super::channel_queue::queue_buffer(&mut app, &theme);
    assert_eq!(lit(&closed, "escapes"), resting, "dark once it closes");
}

#[test]
fn test_the_queue_hold_and_resume_are_icon_buttons() {
    let mut rest = queue_app();
    send_queue(&mut rest, zode_queue());
    let shown = screen(&mut rest).join("\n");
    let pause = Icon::Pause.fallback();
    assert!(shown.contains(pause), "{shown}");

    let (mut app, mut rx) = app_with(zode_queue());
    let rows_now = screen(&mut app);
    let held = click_at(&mut app, &mut rx, on_target(&rows_now, pause), "hold");
    assert_eq!(held, action("hold", None));

    let (mut app, mut rx) = app_with(waiting_queue());
    let rows_now = screen(&mut app);
    let row = line_with(&rows_now, "Merges into main");
    let play = Icon::Play.fallback();
    assert!(rows_now[row].contains(play), "{}", rows_now[row]);
    let queue = app.open_channel_queue().cloned();
    let lines = super::super::channel_queue::queue_lines(queue.as_ref(), 200, &test_theme());
    let said = lines.first().map(ToString::to_string).unwrap_or_default();
    assert!(said.contains("held by COO2: main is"), "{said}");
    let resumed = click_at(&mut app, &mut rx, on_target(&rows_now, play), "resume");
    assert_eq!(resumed, action("resume", None));
    assert!(app.opened_links().is_empty(), "actions open no page");
}

#[test]
fn test_letters_type_into_the_input_and_run_no_action() {
    let (mut app, mut rx) = app_with(waiting_queue());
    screen(&mut app);
    drain(&mut rx);
    for letter in ['r', 'p', 'x', 'u'] {
        press(&mut app, KeyCode::Char(letter));
    }
    assert_eq!(app.input(), "rpxu");
    assert!(drain(&mut rx).is_empty(), "no QueueAction");
}
