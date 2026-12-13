//! An open plan card's body on the desktop: its to-dos as TASKS draws
//! them, wrapped under their words, a line under the overview, grouped
//! by phase.

use super::super::tests::{hosted_at, paint};
use super::tests::{card_rect, colors};
use crate::chat::ChatPainter;
use crate::grid::Metrics;
use crate::scene::Quad;
use aura_ui::events::{ToolData, UiCommand};
use aura_ui_terminal::components::{StatusDot, TaskMark};
use aura_ui_terminal::view::chat::Element;
use aura_ui_terminal::{App, Theme};

/// An app whose chat, `width` cells wide, shows the saved plan `args`
/// open; and the card's block.
fn planned(args: &str, width: u16) -> (App, u64) {
    let mut app = App::new();
    app.process_command(UiCommand::ShowTool(ToolData {
        id: "p1".into(),
        name: "create_plan".into(),
        args: args.into(),
    }));
    app.process_command(UiCommand::CompleteTool {
        id: "p1".into(),
        result: "Plan saved: .aura/plans/p1.plan.md".into(),
        success: true,
    });
    hosted_at(&mut app, (width, 40));
    let doc = &app.chat_view().expect("handed over").doc;
    let block = (doc.blocks.iter())
        .find(
            |block| matches!(block.elements.as_slice(), [.., Element::PlanCard(card)] if card.open),
        )
        .expect("an open plan card")
        .id;
    (app, block)
}

/// The quads in `color` painted inside the card of block `id`.
fn inked(args: &str, width: u16, color: [u8; 4]) -> Vec<Quad> {
    let (app, id) = planned(args, width);
    let mut painter = ChatPainter::default();
    let (out, _) = paint(&app, &mut painter);
    let [x0, y0, x1, y1] = card_rect(&painter, id);
    #[allow(clippy::cast_precision_loss)]
    let inside = |quad: &Quad| {
        let (x, y) = (quad.x as f32, quad.y as f32);
        (x0..x1).contains(&x) && (y0..y1).contains(&y)
    };
    (out.over.into_iter())
        .filter(|quad| inside(quad) && quad.color == color)
        .collect()
}

/// The height of the card of the saved plan `args`.
fn card_height(args: &str) -> f32 {
    let (app, id) = planned(args, 120);
    let mut painter = ChatPainter::default();
    paint(&app, &mut painter);
    let [_, top, _, bottom] = card_rect(&painter, id);
    bottom - top
}

/// The lines `glyphs` are set on, top to bottom, by where the first
/// glyph of each starts: the leftmost x of each.
fn line_starts(glyphs: &[Quad]) -> Vec<i32> {
    let line = Metrics::new(14.0).cell.height;
    let top = glyphs.iter().map(|quad| quad.y).min().unwrap_or_default();
    let mut starts: Vec<(i32, i32)> = Vec::new();
    for quad in glyphs {
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        let row = ((quad.y - top) as f32 / line).round() as i32;
        match starts.iter_mut().find(|(at, _)| *at == row) {
            Some((_, x)) => *x = (*x).min(quad.x),
            None => starts.push((row, quad.x)),
        }
    }
    starts.sort_unstable();
    starts.into_iter().map(|(_, x)| x).collect()
}

#[test]
fn a_wrapped_to_do_starts_every_line_where_its_words_do_right_of_its_mark() {
    let colors = colors();
    assert_ne!(colors.list_primary, colors.text);
    let long = "todo ".repeat(40);
    let args = format!(r#"{{"name":"P","todos":[{{"id":"a","content":"{long}"}}]}}"#);
    let mark = inked(&args, 60, colors.mark(TaskMark::NotStarted));
    // The title, `P`, is in the first tier too: the to-do's words are
    // the rest of it, right of the title's edge.
    let first = inked(&args, 60, colors.list_primary);
    let edge = first.iter().map(|quad| quad.x).min().unwrap_or_default();
    let words: Vec<Quad> = (first.into_iter()).filter(|quad| quad.x > edge).collect();
    let starts = line_starts(&words);
    assert!(starts.len() >= 3, "it wraps: {starts:?}");
    assert!(starts.iter().all(|x| *x == starts[0]), "{starts:?}");
    // The label and the chevron share the mark's gray: the mark is the
    // one on the to-do's rows.
    let rows_top = words.iter().map(|quad| quad.y).min().unwrap_or_default();
    let right = (mark.iter())
        .filter(|quad| quad.y + i32::try_from(quad.h).unwrap() > rows_top)
        .map(|quad| quad.x + i32::try_from(quad.w).unwrap())
        .max();
    assert!(
        right.is_some_and(|right| right < starts[0]),
        "{right:?} {starts:?}"
    );
}

#[test]
fn the_to_do_list_starts_a_line_under_the_overview() {
    let colors = colors();
    let args = r#"{"name":"P","overview":"Why it is worth doing.","todos":[{"id":"a","content":"Shard the store"}]}"#;
    // The title, `P`, is in the first tier too: the to-do's words are
    // the rest of it, right of the title's edge.
    let first = inked(args, 120, colors.list_primary);
    let edge = first.iter().map(|quad| quad.x).min().unwrap();
    let list_top = (first.iter())
        .filter(|quad| quad.x > edge)
        .map(|quad| quad.y)
        .min()
        .unwrap();
    // The label, the overview and the chevron share the second tier.
    let overview_end = (inked(args, 120, colors.list_secondary).iter())
        .filter(|quad| quad.y < list_top)
        .map(|quad| quad.y + i32::try_from(quad.h).unwrap())
        .max()
        .unwrap();
    #[allow(clippy::cast_possible_truncation)]
    let line = Metrics::new(14.0).cell.height as i32;
    assert!(
        list_top - overview_end >= line,
        "{list_top} - {overview_end} against {line}"
    );
}

#[test]
fn a_phased_plan_adds_its_headers_to_the_card() {
    let flat = r#"{"name":"P","todos":[{"id":"a","content":"Rotate"},{"id":"b","content":"Handshake"},{"id":"c","content":"Vectors"}]}"#;
    let phased = r#"{"name":"P","todos":[{"id":"a","content":"Rotate"},{"id":"b","content":"Phase 3: Handshake"},{"id":"c","content":"Vectors"}]}"#;
    let (flat, phased) = (card_height(flat), card_height(phased));
    assert!(phased > flat + 20.0, "{phased} against {flat}");
}

#[test]
fn each_mark_is_drawn_in_the_tasks_panels_color() {
    let theme = Theme::by_name("cyber");
    let colors = colors();
    let pending = colors.mark(TaskMark::NotStarted);
    let done = colors.mark(TaskMark::Dot(StatusDot::Ok));
    let rgba = |color| crate::chat::ChatColors::term(Some(color), [0; 4]);
    assert_eq!(pending, rgba(aura_ui_terminal::design::icon_color(&theme)));
    assert_eq!(done, rgba(theme.colors.success));
    assert_ne!(pending, done);
    let args = r#"{"name":"P","todos":[{"id":"a","content":"New"},{"id":"b","content":"Done","status":"completed"}]}"#;
    assert!(!inked(args, 120, pending).is_empty(), "the pending box");
    assert!(!inked(args, 120, done).is_empty(), "the done dot");
}

/// The bug: the card's marks stayed as the call wrote them, unchecked,
/// while the plan row under the chat counted its steps done.
#[test]
fn the_marks_follow_the_plans_steps_as_they_move() {
    use aura_ui::events::{PlanView, TodoState, TodoView};
    let colors = colors();
    let done = colors.mark(TaskMark::Dot(StatusDot::Ok));
    let args =
        r#"{"name":"P","todos":[{"id":"a","content":"Shard"},{"id":"b","content":"Split"}]}"#;
    let (mut app, id) = planned(args, 120);
    let painted_done = |app: &App| {
        let mut painter = ChatPainter::default();
        let (out, _) = paint(app, &mut painter);
        let [x0, y0, x1, y1] = card_rect(&painter, id);
        #[allow(clippy::cast_precision_loss)]
        (out.over.iter())
            .filter(|quad| quad.color == done)
            .filter(|quad| {
                (x0..x1).contains(&(quad.x as f32)) && (y0..y1).contains(&(quad.y as f32))
            })
            .count()
    };
    assert_eq!(painted_done(&app), 0, "as written: nothing done");
    let step = |content: &str, state: TodoState| -> TodoView {
        serde_json::from_value(serde_json::json!({ "content": content, "state": state })).unwrap()
    };
    app.process_command(UiCommand::SetPlan(Some(PlanView {
        path: ".aura/plans/p1.plan.md".into(),
        name: "P".into(),
        todos: vec![
            step("Shard", TodoState::Completed),
            step("Split", TodoState::InProgress),
        ],
        ..PlanView::default()
    })));
    hosted_at(&mut app, (120, 40));
    assert!(painted_done(&app) > 0, "the first step is ticked off");
}
