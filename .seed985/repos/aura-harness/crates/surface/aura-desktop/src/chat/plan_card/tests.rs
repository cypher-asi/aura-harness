use super::super::tests::{hosted, paint};
use super::*;
use crate::chat::hits::{ChatHit, SpotKind};
use crate::chat::{ChatCanvas, ChatColors, ChatPainter};
use crate::grid::{Metrics, Palette};
use crate::scene::Layers;
use crate::text::TextSystem;
use aura_ui::events::{ToolData, UiCommand};
use aura_ui_terminal::view::chat::{ChatAction, Element};
use aura_ui_terminal::{App, Theme};

const ARGS: &str = r#"{"name":"Scale aura to thousands of agents","plan":"Why."}"#;

/// An app whose chat shows a plan's card, saved or still written, drawn
/// with the chat handed over; and the card's block.
fn planned(saved: bool) -> (App, u64) {
    let mut app = App::new();
    app.process_command(UiCommand::ShowTool(ToolData {
        id: "p1".into(),
        name: "create_plan".into(),
        args: ARGS.into(),
    }));
    if saved {
        app.process_command(UiCommand::CompleteTool {
            id: "p1".into(),
            result: "Plan saved: .aura/plans/gone.plan.md".into(),
            success: true,
        });
    }
    hosted(&mut app);
    let doc = &app.chat_view().expect("handed over").doc;
    let block = (doc.blocks.iter())
        .find(|block| matches!(block.elements.as_slice(), [.., Element::PlanCard(_)]))
        .expect("a plan card")
        .id;
    (app, block)
}

/// The card of block `id` as `painter` last painted it, in the window.
pub(super) fn card_rect(painter: &ChatPainter, id: u64) -> [f32; 4] {
    let top = painter.top_of(id).expect("on screen").round();
    let spots = painter.painted_spots();
    let (_, spots) = spots.iter().find(|(block, _)| *block == id).unwrap();
    let spot = (spots.iter())
        .find(|spot| matches!(spot.kind, SpotKind::Plan))
        .expect("a plan spot");
    let [x0, y0, x1, y1] = spot.rect;
    [x0, top + y0, x1, top + y1]
}

/// Whether `quad`'s top left is inside `rect`.
fn within(quad: &Quad, [x0, y0, x1, y1]: [f32; 4]) -> bool {
    #[allow(clippy::cast_precision_loss)]
    let (x, y) = (quad.x as f32, quad.y as f32);
    (x0..x1).contains(&x) && (y0..y1).contains(&y)
}

pub(super) fn colors() -> ChatColors {
    let theme = Theme::by_name("cyber");
    ChatColors::of(&theme, Palette::from_theme(&theme))
}

#[test]
fn a_plan_card_is_a_rounded_card_in_the_body_that_a_click_opens() {
    let (app, id) = planned(true);
    let mut painter = ChatPainter::default();
    let (out, [left, top, right, bottom]) = paint(&app, &mut painter);
    let rect = card_rect(&painter, id);
    // The avatar beside the header is rounded too, and square.
    let rounded: Vec<&Quad> = (out.under.iter())
        .filter(|quad| quad.radius == CARD_RADIUS || quad.radius == CARD_RADIUS - 1)
        .filter(|quad| quad.w != quad.h)
        .collect();
    assert_eq!(rounded.len(), 2, "its border and its fill");
    assert_eq!(rounded[0].color, colors().faint);
    assert_eq!(
        rounded[1].color,
        colors().background,
        "on the chat's own background, as the plan row is"
    );
    #[allow(clippy::cast_precision_loss)]
    let body = [left as f32, top as f32, right as f32, bottom as f32];
    assert!(rect[0] >= body[0] && rect[2] <= body[2] && rect[1] >= body[1] && rect[3] <= body[3]);
    let hit = painter
        .find(|hit| matches!(hit, ChatHit::Plan { .. }))
        .unwrap();
    let action = painter.hit(hit).and_then(ChatHit::action);
    assert_eq!(action, Some(ChatAction::OpenPlan { block: id }));
}

#[test]
fn only_the_label_of_a_plan_being_written_shimmers() {
    let shimmering = |saved: bool| {
        let (app, id) = planned(saved);
        let mut painter = ChatPainter::default();
        let (out, _) = paint(&app, &mut painter);
        let rect = card_rect(&painter, id);
        (out.over.iter())
            .filter(|quad| within(quad, rect) && matches!(quad.motion, Motion::Shimmer { .. }))
            .count()
    };
    let label = "Creating plan...".chars().filter(|ch| !ch.is_whitespace());
    assert_eq!(shimmering(false), label.count(), "each glyph of its label");
    assert_eq!(shimmering(true), 0, "once saved it holds still");
}

#[test]
fn the_card_under_the_pointer_takes_the_hover_fill() {
    let (app, id) = planned(true);
    let lit = |hovered: Option<u64>| {
        let theme = Theme::by_name("cyber");
        let palette = Palette::from_theme(&theme);
        let view = app.chat_view().unwrap();
        let canvas = ChatCanvas {
            view: Some(view),
            clip: app.chat_clip(),
            grid: crate::chat::GridCells::default(),
            colors: ChatColors::of(&theme, palette),
            slide: 0.0,
            selection: None,
            hovered_link: None,
            hovered_plan: hovered,
            hovered_image: None,
            hovered_code: None,
            input: None,
            now: std::time::Instant::now(),
            edge: None,
        };
        let mut out = Layers::default();
        let mut painter = ChatPainter::default();
        let fonts = (&mut TextSystem::new(), Metrics::new(14.0), palette);
        painter.paint(&canvas, fonts, Point::new(0.0, 0.0), &mut out);
        (out.under.iter())
            .filter(|quad| quad.radius == CARD_RADIUS - 1 && quad.color == colors().card)
            .count()
    };
    assert_eq!(lit(None), 0);
    assert_eq!(lit(Some(id)), 1);
}

const FULL: &str = r#"{"name":"Plan NAME","overview":"Why it is worth doing.","todos":[{"id":"a","content":"Shard the store"},{"id":"b","content":"Split the hub"}]}"#;

/// An app whose chat shows two saved plans with overviews and to-dos,
/// drawn with the chat handed over; and their blocks, oldest first.
fn planned_twice() -> (App, [u64; 2]) {
    let mut app = App::new();
    for (id, name) in [("p1", "One"), ("p2", "Two")] {
        app.process_command(UiCommand::ShowTool(ToolData {
            id: id.into(),
            name: "create_plan".into(),
            args: FULL.replace("NAME", name),
        }));
        app.process_command(UiCommand::CompleteTool {
            id: id.into(),
            result: format!("Plan saved: .aura/plans/{id}.plan.md"),
            success: true,
        });
    }
    hosted(&mut app);
    let doc = &app.chat_view().expect("handed over").doc;
    let blocks: Vec<u64> = (doc.blocks.iter())
        .filter(|block| matches!(block.elements.as_slice(), [.., Element::PlanCard(_)]))
        .map(|block| block.id)
        .collect();
    (app, blocks.try_into().expect("two plan cards"))
}

#[test]
fn only_the_newest_card_is_open_and_taller_for_its_overview_and_to_dos() {
    let (app, [older, newer]) = planned_twice();
    let mut painter = ChatPainter::default();
    paint(&app, &mut painter);
    let height = |id| {
        let [_, top, _, bottom] = card_rect(&painter, id);
        bottom - top
    };
    assert!(
        height(newer) > height(older) * 1.5,
        "{} against {}",
        height(newer),
        height(older)
    );
}

#[test]
fn the_chevron_is_a_spot_before_the_card_and_a_click_on_it_folds() {
    let (app, [older, _]) = planned_twice();
    let mut painter = ChatPainter::default();
    paint(&app, &mut painter);
    let spots = painter.painted_spots();
    let (_, spots) = spots.iter().find(|(block, _)| *block == older).unwrap();
    let kinds: Vec<&SpotKind> = spots.iter().map(|spot| &spot.kind).collect();
    assert!(
        matches!(kinds.as_slice(), [.., SpotKind::PlanFold, SpotKind::Plan]),
        "{kinds:?}"
    );
    let chevron = painter
        .find(|hit| matches!(hit, ChatHit::PlanFold { .. }))
        .unwrap();
    let action = painter.hit(chevron).and_then(ChatHit::action);
    assert_eq!(action, Some(ChatAction::TogglePlan { block: older }));
    let card = card_rect(&painter, older);
    let body = Point::new(card[0] + 4.0, (card[1] + card[3]) / 2.0);
    let action = painter.hit(body).and_then(ChatHit::action);
    assert_eq!(action, Some(ChatAction::OpenPlan { block: older }));
}
