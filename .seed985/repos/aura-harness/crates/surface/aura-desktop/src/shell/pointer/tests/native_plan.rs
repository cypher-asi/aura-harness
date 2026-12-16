//! A plan card in the chat the window draws: the pointer on it is a hand
//! and lights it with the hover fill, a click opens the plan dialog over
//! the chat, and Esc closes it.

use super::native_chat::{click, spot};
use super::*;
use crate::chat::hits::ChatHit;
use aura_ui::events::ToolData;
use aura_ui_terminal::AppState;

const NONE: ModifiersState = ModifiersState::empty();

/// A stage whose chat shows a saved plan's card.
fn planned() -> Stage {
    let mut stage = stage();
    stage.seed(false);
    stage.shell.commands([
        UiCommand::ShowTool(ToolData {
            id: "p1".into(),
            name: "create_plan".into(),
            args: r#"{"name":"Scale aura to thousands of agents","plan":"Why."}"#.into(),
        }),
        UiCommand::CompleteTool {
            id: "p1".into(),
            result: "Plan saved: .aura/plans/gone.plan.md".into(),
            success: true,
        },
    ]);
    stage.draw();
    stage.draw();
    stage
}

#[test]
fn the_pointer_on_a_plan_card_is_a_hand_and_lights_it() {
    let mut stage = planned();
    let card = spot(&stage, |hit| matches!(hit, ChatHit::Plan { .. }));
    stage.shell.pointer_moved(card);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer);
    assert!(stage.shell.dirty(), "the card lights");
    assert!(stage.shell.chat_plan_hover().is_some());
}

#[test]
fn a_click_on_a_plan_card_opens_the_plan_and_esc_closes_it() {
    let mut stage = planned();
    let card = spot(&stage, |hit| matches!(hit, ChatHit::Plan { .. }));
    click(&mut stage, card);
    stage.draw();
    assert_eq!(stage.shell.tabs.front().tui.state(), AppState::ShowingPlan);
    assert!(stage.shell.text().contains("PLAN"), "the dialog is drawn");
    stage.key(NONE, Press::of(NamedKey::Escape));
    assert_ne!(stage.shell.tabs.front().tui.state(), AppState::ShowingPlan);
}

/// Whether each plan card of the stage's chat is open, oldest first.
fn cards_open(stage: &Stage) -> Vec<bool> {
    use aura_ui_terminal::view::chat::Element;
    let view = stage
        .shell
        .tabs
        .front()
        .tui
        .chat_view()
        .expect("handed over");
    (view.doc.blocks.iter())
        .flat_map(|block| block.elements.iter())
        .filter_map(|element| match element {
            Element::PlanCard(card) => Some(card.open),
            _ => None,
        })
        .collect()
}

#[test]
fn an_older_plan_is_folded_and_its_chevron_opens_it_while_its_body_opens_the_plan() {
    let mut stage = planned();
    stage.shell.commands([
        UiCommand::ShowTool(ToolData {
            id: "p2".into(),
            name: "create_plan".into(),
            args: r#"{"name":"Shard the store","overview":"Why.","todos":[{"id":"a","content":"Split"}]}"#
                .into(),
        }),
        UiCommand::CompleteTool {
            id: "p2".into(),
            result: "Plan saved: .aura/plans/shard.plan.md".into(),
            success: true,
        },
    ]);
    stage.draw();
    stage.draw();
    assert_eq!(cards_open(&stage), [false, true], "only the newest is open");

    let chevron = spot(&stage, |hit| matches!(hit, ChatHit::PlanFold { .. }));
    let hit = stage.shell.painter.chat().hit(chevron);
    let Some(ChatHit::PlanFold { block }) = hit else {
        panic!("the chevron: {hit:?}")
    };
    stage.shell.pointer_moved(chevron);
    assert_eq!(
        stage.shell.chat_plan_hover(),
        Some(block),
        "it lights the card"
    );
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer);
    click(&mut stage, chevron);
    stage.draw();
    stage.draw();
    assert_eq!(cards_open(&stage), [true, true], "the older one opened");
    assert_ne!(stage.shell.tabs.front().tui.state(), AppState::ShowingPlan);

    let card = spot(
        &stage,
        |hit| matches!(hit, ChatHit::Plan { block: b } if *b == block),
    );
    click(&mut stage, card);
    stage.draw();
    assert_eq!(stage.shell.tabs.front().tui.state(), AppState::ShowingPlan);
}

/// The stage's chat painter.
fn chat_of(stage: &Stage) -> &crate::chat::ChatPainter {
    stage.shell.painter.chat()
}

#[test]
fn a_plan_card_folds_with_the_motion_as_its_chevron_turns() {
    use aura_ui::design::FOLD;
    let mut stage = planned();
    assert_eq!(cards_open(&stage), [true], "the newest plan is open");
    let chevron = spot(&stage, |hit| matches!(hit, ChatHit::PlanFold { .. }));
    let Some(ChatHit::PlanFold { block }) = stage.shell.painter.chat().hit(chevron) else {
        panic!("the chevron");
    };
    assert!(
        chat_of(&stage).chevron_of(block).is_some(),
        "drawn in pixels"
    );
    let open = chat_of(&stage).bottom_of(block).unwrap();

    click(&mut stage, chevron);
    stage.draw();
    assert_eq!(cards_open(&stage), [false], "the card folded");
    assert!(chat_of(&stage).folding(stage.now), "with the fold motion");
    let closed = chat_of(&stage).bottom_of(block).unwrap();
    assert!(closed < open, "{closed} against {open}");
    let drawn = |stage: &Stage| chat_of(stage).drawn_bottom_of(block, stage.now).unwrap();
    assert!((drawn(&stage) - open).abs() < 0.5, "it starts open");

    stage.now += FOLD / 3;
    stage.draw();
    let part = drawn(&stage);
    assert!(closed < part && part < open, "part way: {part}");

    stage.now += FOLD;
    stage.draw();
    assert!(!chat_of(&stage).folding(stage.now), "over at FOLD");
    assert!((drawn(&stage) - closed).abs() < 0.5, "it ends folded");
}
