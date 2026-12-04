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
