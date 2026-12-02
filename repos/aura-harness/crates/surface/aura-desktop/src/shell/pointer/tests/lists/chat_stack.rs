use super::*;
use aura_ui::events::{PlanView, QueuedItemView, TodoState, TodoView};

#[test]
fn a_click_on_a_dot_in_the_chat_lists_turns_nothing() {
    let mut stage = stage();
    seed_chat_lists(&mut stage);

    let item = row_of(&stage, "Write the lexer");
    click_glyph(&mut stage, item, "◐");
    stage.now += Duration::from_millis(50);
    stage.draw();
    let cells = stage.shell.shown_row(item);
    assert!(
        cells.iter().any(|cell| cell.symbol() == "◐"),
        "a to-do stays a dot"
    );
    assert!(
        cells.iter().all(|cell| !is_folding(cell.symbol())),
        "a dot does not turn"
    );

    let plan = row_of(&stage, "Fix the footer links");
    click_glyph(&mut stage, plan, "●");
    stage.now += Duration::from_millis(50);
    stage.draw();
    assert!(
        stage
            .shell
            .shown_row(plan)
            .iter()
            .any(|cell| cell.symbol() == "●"),
        "a plan stays a dot"
    );
}

#[test]
fn folding_the_chat_lists_turns_their_chevrons_and_moves_the_rows() {
    let turned = |degrees: f32| crate::shapes::chevron(degrees).to_string();
    let mut stage = stage();
    seed_chat_lists(&mut stage);

    // Finished to-dos opens, from pointing right.
    let opening = [turned(0.0), turned(64.0), "▾".to_string()];
    assert_header_turns(&mut stage, "Finished to-dos", "▸", &opening);
    // The queue header folds: the same turn, the other way.
    let folding = [turned(90.0), turned(26.0), "▸".to_string()];
    assert_header_turns(&mut stage, "queued", "▾", &folding);
    // The to-do header folds the drawer.
    assert_header_turns(&mut stage, "active", "▾", &folding);
}

/// A plan with one to-do, a finished and an open to-do, and a queued
/// message: every list the chat stacks under its body.
fn seed_chat_lists(stage: &mut Stage) {
    stage.seed(false);
    stage.shell.commands([
        UiCommand::SetPlan(Some(PlanView {
            path: ".aura/plans/footer.plan.md".into(),
            name: "Fix the footer links".into(),
            todos: vec![todo("Write the lexer", TodoState::InProgress)],
            ..PlanView::default()
        })),
        UiCommand::SetTodos(vec![
            todo("Read the parser", TodoState::Completed),
            todo("Write the lexer", TodoState::InProgress),
        ]),
        UiCommand::SetQueue(vec![QueuedItemView {
            id: 1,
            text: "Fix the header too".into(),
            editable: true,
        }]),
    ]);
    stage.draw();
}

/// A to-do saying `content`, in `state`.
fn todo(content: &str, state: TodoState) -> TodoView {
    TodoView {
        content: content.to_string(),
        state,
        assignee: None,
        task: None,
        proof: None,
    }
}

/// Click the chevron, `from`, of the chat header whose row holds
/// `needle`, and check it shows `turns` at the start of its turn, a third
/// of the way through and at the end, the rows under it moving meanwhile.
/// The column reflows, so the header is found again after each draw.
fn assert_header_turns(stage: &mut Stage, needle: &str, from: &str, turns: &[String; 3]) {
    let row = row_of(stage, needle);
    click_glyph(stage, row, from);
    stage.draw();
    assert_eq!(chevron_before(stage, needle), turns[0], "{needle}: starts");
    let parked = placed(stage);
    stage.now += Duration::from_millis(50);
    stage.draw();
    assert_eq!(
        chevron_before(stage, needle),
        turns[1],
        "{needle}: part way"
    );
    assert_ne!(placed(stage), parked, "{needle}: the rows under it move");
    stage.now += Duration::from_millis(150);
    stage.draw();
    assert_eq!(chevron_before(stage, needle), turns[2], "{needle}: done");
}

/// The fold chevron of the header whose row holds `needle`. The chat
/// column shares its grid rows with the side panels, so it is the one
/// just before the header's words.
fn chevron_before(stage: &Stage, needle: &str) -> String {
    let cells = stage.shell.shown_row(row_of(stage, needle));
    let text: String = cells.iter().map(|cell| cell.symbol()).collect();
    let byte = text.find(needle).unwrap_or(text.len());
    let mut seen = 0;
    let at = cells
        .iter()
        .position(|cell| {
            let reached = seen >= byte;
            seen += cell.symbol().len();
            reached
        })
        .unwrap_or(cells.len());
    cells[..at]
        .iter()
        .rev()
        .find(|cell| is_folding(cell.symbol()))
        .map(|cell| cell.symbol().to_string())
        .unwrap_or_default()
}

/// Whether `symbol` is a fold chevron, at rest or part way through its
/// turn.
fn is_folding(symbol: &str) -> bool {
    symbol == "▸"
        || symbol == "▾"
        || symbol
            .chars()
            .any(|glyph| ('\u{10FE00}'..='\u{10FE2D}').contains(&glyph))
}

/// The tops of every quad of the frame, in order: they change when any
/// row moves.
fn placed(stage: &Stage) -> Vec<i32> {
    let mut ys: Vec<i32> = stage
        .shell
        .painter
        .scene()
        .quads
        .iter()
        .map(|quad| quad.y)
        .collect();
    ys.sort_unstable();
    ys
}
