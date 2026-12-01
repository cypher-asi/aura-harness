//! The plan row at the top of the drawer: the plan the agent works to,
//! two rows, as its items are, opening the plan on a click.

use super::*;
use crate::events::PlanView;

fn plan(stage: Option<&str>) -> UiCommand {
    UiCommand::SetPlan(Some(PlanView {
        path: ".aura/plans/footer.plan.md".to_string(),
        name: "Fix the footer links".to_string(),
        todos: vec![
            todo("Read the parser", TodoState::Completed),
            todo("Write the lexer", TodoState::InProgress),
            todo("Run the tests", TodoState::Pending),
        ],
        stage: stage.map(str::to_string),
        ..PlanView::default()
    }))
}

/// What the drawer's plan row says on its second row: the bordered cell
/// under the plan's `▤`. The rest of the screen row is other panels' (the
/// TASKS panel's two-row items among them).
fn plan_detail(rows: &[String], title_at: usize) -> String {
    let title: Vec<char> = rows[title_at].chars().collect();
    let column = title.iter().position(|&c| c == '▤').expect("the plan row");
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
    app.process_command(three_todos());
    app.process_command(plan(Some("Building")));
    let rows = rows_of(&mut app, 40);
    let (at, _) = header(&rows).expect("header");
    assert!(
        rows[at + 1].contains("▤ Fix the footer links"),
        "{}",
        rows[at + 1]
    );
    assert!(
        rows[at + 1].contains("1/3"),
        "its progress: {}",
        rows[at + 1]
    );
    assert_eq!(
        plan_detail(&rows, at + 1),
        "plan · building",
        "{}",
        rows[at + 2]
    );
    let (lexer, _) = row_with(&rows, "Write the lexer").expect("its items follow");
    assert!(lexer > at + 2);
}

#[test]
fn a_plan_the_user_builds_says_plan_and_no_plan_shows_no_row() {
    let mut app = App::new();
    app.process_command(three_todos());
    app.process_command(plan(None));
    let rows = rows_of(&mut app, 40);
    let (at, _) = header(&rows).expect("header");
    assert_eq!(plan_detail(&rows, at + 1), "plan", "{}", rows[at + 2]);

    app.process_command(UiCommand::SetPlan(None));
    let rows = rows_of(&mut app, 40);
    assert!(row_with(&rows, "▤").is_none(), "no plan, no row");
}

#[test]
fn a_click_on_the_plan_row_tries_to_open_the_plan() {
    let mut app = App::new();
    app.process_command(three_todos());
    app.process_command(plan(None));
    let rows = rows_of(&mut app, 40);
    // Without a sandbox there is nothing to open, but the press is the
    // plan row's: no item opens and the drawer stays as it is.
    click_on(&mut app, &rows, "Fix the footer links");
    assert!(app.todo_drawer_shown());
    assert!(
        !app.todo_drawer_folded(),
        "a click on the plan does not fold the drawer"
    );
}
