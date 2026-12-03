//! `+N more` expands the queued-messages panel, `Show less` under its
//! entries takes it back to its first view, `+N more` and all, and
//! `+N more` then expands it again.

use super::{fg_of, press, queue_of, row_with, rows_in};
use crate::events::{AgentSummary, UiCommand};
use crate::renderer::list_drawer::SHOW_LESS;
use crate::{App, Theme};
use crossterm::event::{MouseButton, MouseEventKind};
use ratatui::layout::Rect;

/// A screen tall enough for an expanded panel.
const TALL: u16 = 50;

/// An app with `count` queued entries, `m1` on, drawn once.
fn queued(count: usize) -> App {
    let mut app = App::new();
    app.process_command(queue_of_count(count));
    let _ = rows_in(&mut app, TALL);
    app
}

fn queue_of_count(count: usize) -> UiCommand {
    let texts: Vec<String> = (1..=count).map(|i| format!("m{i}")).collect();
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    queue_of(&texts)
}

/// A left click on `area`, then a frame.
fn click(app: &mut App, area: Option<Rect>) -> Vec<String> {
    let area = area.expect("the part is drawn");
    press(
        app,
        MouseEventKind::Down(MouseButton::Left),
        (area.x, area.y),
    );
    press(app, MouseEventKind::Up(MouseButton::Left), (area.x, area.y));
    rows_in(app, TALL)
}

fn click_more(app: &mut App) -> Vec<String> {
    let more = app.queue_areas().more;
    click(app, more)
}

fn click_less(app: &mut App) -> Vec<String> {
    let less = app.queue_areas().less;
    click(app, less)
}

/// Whether `rows` show the first view: `m1` to `m5`, `+N more` with the
/// `hidden` rest, and no `Show less`.
fn is_first_view(rows: &[String], hidden: usize) -> bool {
    let more = format!("+{hidden} more");
    (1..=5).all(|i| row_with(rows, &format!("m{i} ")).is_some())
        && row_with(rows, "m6 ").is_none()
        && row_with(rows, &more).is_some()
        && row_with(rows, SHOW_LESS).is_none()
}

#[test]
fn show_less_collapses_what_more_expanded_and_more_expands_again() {
    let mut app = queued(8);
    let first = rows_in(&mut app, TALL);
    assert!(is_first_view(&first, 3), "{}", first.join("\n"));

    let expanded = click_more(&mut app);
    let (last, _) = row_with(&expanded, "m8 ").expect("every entry");
    let (less, _) = row_with(&expanded, SHOW_LESS).expect("Show less");
    assert_eq!(less, last + 2, "straight under the last entry's detail");
    assert!(row_with(&expanded, " more").is_none(), "nothing left out");
    assert!(app.queue_expanded());

    let collapsed = click_less(&mut app);
    assert_eq!(collapsed, first, "the first view again");
    assert!(!app.queue_expanded());

    let again = click_more(&mut app);
    assert!(row_with(&again, "m8 ").is_some() && row_with(&again, SHOW_LESS).is_some());
}

#[test]
fn a_long_queue_expands_pages_on_and_shows_less_from_any_page() {
    let mut app = queued(14);
    assert!(is_first_view(&rows_in(&mut app, TALL), 9));

    let expanded = click_more(&mut app);
    assert!(
        row_with(&expanded, "m9 ").is_some(),
        "{}",
        expanded.join("\n")
    );
    assert!(row_with(&expanded, "m10 ").is_none());
    assert!(row_with(&expanded, "+5 more").is_some());
    assert!(row_with(&expanded, SHOW_LESS).is_some());

    let paged = click_more(&mut app);
    assert!(row_with(&paged, "m14 ").is_some(), "{}", paged.join("\n"));
    assert!(row_with(&paged, SHOW_LESS).is_some(), "still expanded");

    let collapsed = click_less(&mut app);
    assert!(is_first_view(&collapsed, 9), "{}", collapsed.join("\n"));
}

#[test]
fn show_less_lights_under_the_pointer_as_more_does() {
    let mut app = queued(8);
    let _ = click_more(&mut app);
    let theme = Theme::cyber();
    let fg = |app: &mut App| {
        let backend = ratatui::backend::TestBackend::new(160, TALL);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal
            .draw(|frame| crate::renderer::render(frame, app, &theme))
            .unwrap();
        fg_of(terminal.backend().buffer(), SHOW_LESS)
    };
    assert_eq!(fg(&mut app), Some(theme.colors.muted));
    let less = app.queue_areas().less.expect("Show less");
    press(&mut app, MouseEventKind::Moved, (less.x + 4, less.y));
    assert_eq!(fg(&mut app), Some(theme.colors.foreground));
}

#[test]
fn folding_a_shorter_queue_or_another_agent_brings_back_the_first_view() {
    // Folded and opened again.
    let mut app = queued(8);
    let _ = click_more(&mut app);
    app.toggle_queue_collapsed();
    app.toggle_queue_collapsed();
    assert!(is_first_view(&rows_in(&mut app, TALL), 3));

    // A queue the first view fits, then a longer one again.
    let _ = click_more(&mut app);
    app.process_command(queue_of_count(5));
    assert!(row_with(&rows_in(&mut app, TALL), SHOW_LESS).is_none());
    app.process_command(queue_of_count(8));
    assert!(is_first_view(&rows_in(&mut app, TALL), 3));

    // Another agent on screen, then this one again.
    let agent = |id: &str| AgentSummary {
        id: id.to_string(),
        name: id.to_uppercase(),
        ..Default::default()
    };
    let mut app = App::new();
    app.process_command(UiCommand::SetAgents(vec![agent("aa"), agent("bb")]));
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    app.process_command(queue_of_count(8));
    let _ = rows_in(&mut app, TALL);
    let _ = click_more(&mut app);
    assert!(app.queue_expanded());
    app.process_command(UiCommand::SetActiveAgent("bb".to_string()));
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    app.process_command(queue_of_count(8));
    assert!(!app.queue_expanded());
    assert!(is_first_view(&rows_in(&mut app, TALL), 3));
}
