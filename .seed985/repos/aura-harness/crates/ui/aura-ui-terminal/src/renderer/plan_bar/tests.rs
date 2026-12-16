//! The plan bar under the Chat body: one row for the plan the agent works
//! to, above the to-do drawer and the queued messages, whether or not any
//! of those show, opening the plan on a click.

use crate::app::DetailView;
use crate::events::{PlanView, QueuedItemView, TodoState, TodoView, UiCommand};
use crate::{App, Theme};
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::buffer::Buffer;

mod columns;
mod step;

fn todo(content: &str, state: TodoState) -> TodoView {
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

fn plan_view(stage: Option<&str>) -> PlanView {
    PlanView {
        path: ".aura/plans/footer.plan.md".to_string(),
        name: "Fix the footer links".to_string(),
        todos: vec![
            todo("Read the parser", TodoState::Completed),
            todo("Write the lexer", TodoState::InProgress),
            todo("Run the tests", TodoState::Pending),
        ],
        stage: stage.map(str::to_string),
        ..PlanView::default()
    }
}

fn plan(stage: Option<&str>) -> UiCommand {
    UiCommand::SetPlan(Some(plan_view(stage)))
}

fn open_todos() -> UiCommand {
    UiCommand::SetTodos(vec![
        todo("Write the lexer", TodoState::InProgress),
        todo("Run the tests", TodoState::Pending),
    ])
}

fn queued() -> UiCommand {
    UiCommand::SetQueue(vec![QueuedItemView {
        id: 1,
        text: "Fix the header too".to_string(),
        editable: true,
        urgent: false,
    }])
}

fn buffer_of(app: &mut App, height: u16) -> Buffer {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(160, height)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, app, &Theme::cyber()))
        .unwrap();
    terminal.backend().buffer().clone()
}

fn rows_of(app: &mut App, height: u16) -> Vec<String> {
    let buffer = buffer_of(app, height);
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect()
}

fn rows(app: &mut App) -> Vec<String> {
    rows_of(app, 40)
}

/// The rows naming the plan with its mark.
fn plan_rows(rows: &[String]) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, row)| row.contains("Fix the footer links"))
        .map(|(at, _)| at)
        .collect()
}

/// Column where `needle` starts, on the row that holds it.
fn text_column(rows: &[String], needle: &str) -> usize {
    let row = rows
        .iter()
        .find(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?}:\n{}", rows.join("\n")));
    row.find(needle).map_or(0, |at| row[..at].chars().count())
}

#[test]
fn the_stack_shares_one_text_column() {
    let mut app = App::new();
    app.process_command(plan(Some("building")));
    app.process_command(UiCommand::SetTodos(vec![
        todo("Read the parser", TodoState::Completed),
        todo("Write the lexer", TodoState::InProgress),
    ]));
    app.process_command(queued());
    let rows = rows(&mut app);
    let column = text_column(&rows, "Fix the footer links");
    for needle in [
        "plan · building",
        "Write the lexer",
        "Active (1)",
        "Finished to-dos",
        "Fix the header too",
        "your message",
        "Ask anything",
    ] {
        assert_eq!(text_column(&rows, needle), column, "{needle}");
    }
}

fn row_with(rows: &[String], needle: &str) -> Option<usize> {
    rows.iter().rposition(|row| row.contains(needle))
}

/// The cell where `needle` starts on the last row holding it.
fn cell_of(rows: &[String], needle: &str) -> (u16, u16) {
    let at = row_with(rows, needle).unwrap_or_else(|| panic!("no {needle:?}"));
    let row = &rows[at];
    let column = row.find(needle).map_or(0, |x| row[..x].chars().count());
    (u16::try_from(column).unwrap(), u16::try_from(at).unwrap())
}

fn mouse(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16)) {
    app.handle_mouse(MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::empty(),
    });
}

/// What the plan's second row says: the bordered cell under the `●`.
fn plan_detail(rows: &[String], title_at: usize) -> String {
    let title: Vec<char> = rows[title_at].chars().collect();
    let column = title.iter().position(|&c| c == '●').expect("the plan row");
    let detail: Vec<char> = rows[title_at + 1].chars().collect();
    let start = detail[..column]
        .iter()
        .rposition(|&c| c == '│')
        .map_or(0, |at| at + 1);
    let end = detail[column..]
        .iter()
        .position(|&c| c == '│')
        .map_or(detail.len(), |at| column + at);
    detail[start..end]
        .iter()
        .collect::<String>()
        .trim()
        .to_string()
}

#[test]
fn the_plan_heads_the_drawer_on_two_rows_with_its_stage() {
    let mut app = App::new();
    app.process_command(open_todos());
    app.process_command(plan(Some("Building")));
    let rows = rows(&mut app);
    let [at] = plan_rows(&rows)[..] else {
        panic!("one plan row:\n{}", rows.join("\n"));
    };
    assert!(rows[at].contains("1/3"), "its progress: {}", rows[at]);
    assert_eq!(
        plan_detail(&rows, at),
        "plan · building",
        "{}",
        rows[at + 1]
    );
    assert!(
        rows[at - 1].contains('├'),
        "under the chat: {}",
        rows[at - 1]
    );
    assert!(
        rows[at + 2].contains('├'),
        "its own border: {}",
        rows[at + 2]
    );
    let drawer = row_with(&rows, "1 active").expect("the drawer's header");
    assert_eq!(drawer, at + 3, "the drawer follows the bar");
    let lexer = row_with(&rows, "Write the lexer").expect("its items follow");
    assert!(lexer > drawer);
}

#[test]
fn a_plan_the_user_builds_says_plan_and_no_plan_shows_no_row() {
    let mut app = App::new();
    app.process_command(open_todos());
    app.process_command(plan(None));
    let rows = rows(&mut app);
    let at = plan_rows(&rows)[0];
    assert_eq!(plan_detail(&rows, at), "plan", "{}", rows[at + 1]);

    app.process_command(UiCommand::SetPlan(None));
    let rows = self::rows(&mut app);
    assert!(plan_rows(&rows).is_empty(), "no plan, no row");
    assert!(row_with(&rows, "1 active").is_some(), "the drawer stays");
}

#[test]
fn the_plan_shows_with_no_to_dos_and_nothing_queued() {
    let mut app = App::new();
    app.process_command(plan(Some("Planning")));
    assert!(!app.todo_drawer_shown());
    let rows = rows(&mut app);
    let [at] = plan_rows(&rows)[..] else {
        panic!("the plan shows on its own:\n{}", rows.join("\n"));
    };
    assert_eq!(plan_detail(&rows, at), "plan · planning");
    assert!(row_with(&rows, "active").is_none(), "no drawer");
}

#[test]
fn the_plan_heads_queued_messages_without_to_dos() {
    let mut app = App::new();
    app.process_command(queued());
    app.process_command(plan(None));
    let rows = rows(&mut app);
    let [at] = plan_rows(&rows)[..] else {
        panic!("one plan row:\n{}", rows.join("\n"));
    };
    assert!(
        rows[at + 3].contains("1 queued"),
        "the queue follows the bar:\n{}",
        rows.join("\n")
    );
    let queue = at + 3;
    assert!(row_with(&rows, "Fix the header too").unwrap() > queue);
}

#[test]
fn one_plan_row_heads_to_dos_and_queued_messages_alike() {
    let mut app = App::new();
    app.process_command(open_todos());
    app.process_command(queued());
    app.process_command(plan(None));
    let rows = rows(&mut app);
    let [at] = plan_rows(&rows)[..] else {
        panic!("one plan row, not two:\n{}", rows.join("\n"));
    };
    assert!(rows[at].contains('●'), "a dot, not a chevron: {}", rows[at]);
    let drawer = row_with(&rows, "1 active").expect("the drawer");
    let queue = row_with(&rows, "1 queued").expect("the queue");
    assert!(at < drawer && drawer < queue, "{at} {drawer} {queue}");
}

#[test]
fn a_plan_without_a_name_shows_no_row() {
    let mut app = App::new();
    app.process_command(UiCommand::SetPlan(Some(PlanView {
        name: "  ".to_string(),
        ..plan_view(None)
    })));
    let mut bare = App::new();
    assert_eq!(
        rows(&mut app).len(),
        rows(&mut bare).len(),
        "a nameless plan draws no bar"
    );
}

#[test]
fn a_click_on_the_plan_row_opens_the_plan() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join(".aura/plans")).unwrap();
    std::fs::write(
        dir.path().join(".aura/plans/footer.plan.md"),
        "# Fix the footer links\n\nMend every link in the footer.\n",
    )
    .unwrap();
    let mut app = App::new();
    app.process_command(UiCommand::SetSandboxRoot(dir.path().to_path_buf()));
    app.process_command(plan(None));
    let rows = rows(&mut app);
    // A press elsewhere in the chat column opens nothing.
    let (column, row) = cell_of(&rows, "Fix the footer links");
    mouse(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (column, row + 2),
    );
    assert!(app.detail_view().is_none(), "the border is not the plan");

    let detail = (column, row + 1);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), detail);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), detail);
    assert!(
        matches!(app.detail_view(), Some(DetailView::Plan(_))),
        "either row opens the plan"
    );
}

#[test]
fn the_pointer_lights_both_rows() {
    let mut app = App::new();
    app.process_command(plan(None));
    let rows = rows(&mut app);
    let (column, row) = cell_of(&rows, "Fix the footer links");
    mouse(&mut app, MouseEventKind::Moved, (column, row));
    let buffer = buffer_of(&mut app, 40);
    let hover = Theme::cyber().colors.surface_hover;
    assert_eq!(buffer[(column, row)].bg, hover);
    assert_eq!(buffer[(column, row + 1)].bg, hover);

    mouse(&mut app, MouseEventKind::Moved, (column, row + 4));
    let buffer = buffer_of(&mut app, 40);
    assert_ne!(buffer[(column, row)].bg, hover, "off it, it goes out");
}

#[test]
fn on_a_short_screen_the_drawer_gives_up_rows_before_the_plan() {
    let mut app = App::new();
    app.process_command(UiCommand::SetTodos(
        (0..12)
            .map(|i| todo(&format!("Step {i}"), TodoState::Pending))
            .collect(),
    ));
    app.process_command(plan(None));
    let tall = rows_of(&mut app, 60);
    let short = rows_of(&mut app, 18);
    let drawer_rows = |rows: &[String]| rows.iter().filter(|r| r.contains("Step ")).count();
    assert!(
        drawer_rows(&short) < drawer_rows(&tall),
        "the drawer went short:\n{}",
        short.join("\n")
    );
    let [at] = plan_rows(&short)[..] else {
        panic!("the plan keeps its row:\n{}", short.join("\n"));
    };
    assert_eq!(plan_detail(&short, at), "plan");
}
