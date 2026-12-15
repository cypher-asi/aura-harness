//! The chat's lists fold with their chevrons, and the boxes around them
//! grow and shrink with the turn instead of jumping.

use super::support::{cell_point, click_glyph, row_of};
use super::*;
use crate::scene::Fill;
use crate::shapes::{chevron_in, ChevronFace};
use aura_ui::icon::Icon;

/// A chat with a plan, two to-dos, one of them finished, and a message
/// queued.
fn chat_lists() -> Stage {
    use aura_ui::events::{PlanView, QueuedItemView, TodoState, TodoView};

    let todo = |content: &str, state| TodoView {
        id: None,
        content: content.to_string(),
        state,
        assignee: None,
        task: None,
        blocked_by: None,
        ready: false,
        proof: None,
    };
    let mut stage = stage();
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
            urgent: false,
        }]),
    ]);
    stage.draw();
    stage
}

/// Whether `symbol` is a fold chevron, pointing either way or part way
/// round.
fn folding(symbol: &str) -> bool {
    symbol == "▸"
        || symbol == "▾"
        || symbol == aura_ui::icon::Icon::FoldClosed.hosted()
        || symbol == aura_ui::icon::Icon::FoldOpen.hosted()
        || symbol.chars().any(|glyph| {
            ('\u{10FE00}'..='\u{10FE2D}').contains(&glyph)
                || ('\u{10FD00}'..='\u{10FD2D}').contains(&glyph)
        })
}

/// The cell of the chevron just before `needle`, and the chevron. The
/// chat column shares its grid rows with the side panels, so it is the
/// last one before the words.
pub(super) fn chevron_before(stage: &Stage, needle: &str) -> (Position, String) {
    let row = row_of(stage, needle);
    let cells = stage.shell.shown_row(row);
    let mut text = String::new();
    let mut starts = Vec::new();
    for cell in cells.iter() {
        starts.push(text.len());
        text.push_str(cell.symbol());
    }
    let at = text.find(needle).expect(needle);
    let words = starts.partition_point(|&start| start < at);
    let col = cells[..words]
        .iter()
        .rposition(|cell| folding(cell.symbol()))
        .unwrap_or_else(|| panic!("a chevron before {needle}"));
    let at = Position::new(u16::try_from(col).unwrap(), row);
    (at, cells[col].symbol().to_string())
}

/// The pixel rows of the box edges painted across the chat's last column
/// inside its right border, top to bottom.
#[allow(clippy::cast_precision_loss)]
fn edges(stage: &Stage) -> Vec<i32> {
    let shell = &stage.shell;
    let metrics = shell.metrics;
    let origin = metrics.origin(shell.grid_area(), shell.cols);
    let x = stage.chat().area.right().saturating_sub(2);
    let left = origin.x + f32::from(x) * metrics.cell.width;
    let right = left + metrics.cell.width;
    let mut ys: Vec<i32> = shell
        .painter
        .scene()
        .quads
        .iter()
        .filter(|quad| quad.fill == Fill::Solid && quad.h <= 3)
        .filter(|quad| {
            let middle = quad.x as f32 + quad.w as f32 / 2.0;
            (left..right).contains(&middle) && quad.w as f32 >= metrics.cell.width / 2.0
        })
        .map(|quad| quad.y)
        .collect();
    ys.sort_unstable();
    ys.dedup();
    ys
}

/// What a click on the chevron before `needle` draws: the chat's box
/// edges and that chevron, before the click, as it lands, 50 ms on, and
/// once the turn is done.
fn fold(stage: &mut Stage, needle: &str) -> ([Vec<i32>; 4], [String; 4]) {
    let (at, _) = chevron_before(stage, needle);
    stage.shell.pointer_moved(cell_point(stage, at.x, at.y));
    stage.draw();
    let mut drawn = Vec::new();
    let mut chevrons = Vec::new();
    let mut look = |stage: &Stage| {
        drawn.push(edges(stage));
        chevrons.push(chevron_before(stage, needle).1);
    };
    look(stage);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    look(stage);
    stage.now += Duration::from_millis(50);
    stage.draw();
    look(stage);
    stage.now += Duration::from_millis(150);
    stage.draw();
    look(stage);
    (drawn.try_into().unwrap(), chevrons.try_into().unwrap())
}

/// How a fold chevron shown as `first` is drawn: sketched where the grid
/// draws `▸`, Carbon's where it hands the front end the fold icons.
pub(super) fn face(first: &str) -> ChevronFace {
    if first == "▸" || first == "▾" {
        ChevronFace::Sketched
    } else {
        ChevronFace::Carbon
    }
}

/// A chevron of `face` turned `degrees` toward pointing down.
pub(super) fn turned(face: ChevronFace, degrees: f32) -> String {
    chevron_in(face, degrees).to_string()
}

/// A chevron of `face` at rest, open or folded.
pub(super) fn rest(face: ChevronFace, open: bool) -> String {
    match (face, open) {
        (ChevronFace::Sketched, true) => "▾".to_string(),
        (ChevronFace::Sketched, false) => "▸".to_string(),
        (ChevronFace::Carbon, true) => Icon::FoldOpen.hosted().to_string(),
        (ChevronFace::Carbon, false) => Icon::FoldClosed.hosted().to_string(),
    }
}

#[test]
fn folding_the_chat_lists_moves_their_boxes_with_the_turning_chevron() {
    let mut stage = chat_lists();
    let (edges, chevron) = fold(&mut stage, "Finished to-dos");
    let f = face(&chevron[0]);
    let opening = [
        rest(f, false),
        turned(f, 0.0),
        turned(f, 64.0),
        rest(f, true),
    ];
    assert_eq!(chevron, opening, "Finished to-dos opens");
    assert_eq!(
        edges[1], edges[0],
        "as the click lands, the boxes are where they were"
    );
    assert!(
        edges[2] != edges[0] && edges[2] != edges[3],
        "a third of the way in, they are on their way: {edges:?}"
    );
    assert_ne!(edges[3], edges[0], "open, the boxes over it are higher");

    for needle in ["queued", "active"] {
        let (edges, chevron) = fold(&mut stage, needle);
        let f = face(&chevron[0]);
        let closing = [
            rest(f, true),
            turned(f, 90.0),
            turned(f, 26.0),
            rest(f, false),
        ];
        assert_eq!(chevron, closing, "{needle} shuts");
        assert_eq!(
            edges[1], edges[0],
            "{needle}: the boxes start where they were"
        );
        assert!(
            edges[2] != edges[0] && edges[2] != edges[3],
            "{needle}: part way, the boxes are part way: {edges:?}"
        );
        assert_ne!(
            edges[3], edges[0],
            "{needle}: shut, the boxes over it are lower"
        );
    }
}

#[test]
fn a_dot_in_the_chat_lists_opens_nothing_and_does_not_turn() {
    let mut stage = chat_lists();
    for (needle, dot) in [("Write the lexer", "◐"), ("Fix the footer links", "●")] {
        let row = row_of(&stage, needle);
        click_glyph(&mut stage, row, dot);
        stage.now += Duration::from_millis(50);
        stage.draw();
        let cells = stage.shell.shown_row(row);
        assert!(
            cells.iter().any(|cell| cell.symbol() == dot),
            "{needle} stays a dot"
        );
        assert!(
            cells.iter().all(|cell| !folding(cell.symbol())),
            "{needle}: a dot does not turn"
        );
    }
}
