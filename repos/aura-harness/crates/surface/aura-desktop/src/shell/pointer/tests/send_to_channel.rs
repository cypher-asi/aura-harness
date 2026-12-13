//! "Send to channel" on the desktop: a right click on a message the user
//! sent, or on a to-do of a plan card, in the chat the window draws opens
//! the menu with it.

use super::native_chat::spot;
use super::queue_menu::click_over_lists;
use super::support::{cell_of, row_of};
use super::*;
use crate::chat::hits::ChatHit;
use aura_ui::events::{ChannelSummary, MessageData, MessageRole, TodoState, TodoView, ToolData};
use aura_ui_terminal::view::chat::ChatAction;

const PLAN: &str = r#"{"name":"Ship","overview":"Ship it.","todos":[{"id":"parse","content":"Parse"},{"id":"tag","content":"Tag it"}]}"#;

/// A stage with a channel to send to, a message the user sent and a
/// saved plan whose to-dos are on the agent's list.
fn sendable() -> Stage {
    let mut stage = stage();
    stage.seed(false);
    let todo = |id: &str, content: &str| TodoView {
        id: Some(id.into()),
        content: content.into(),
        state: TodoState::Pending,
        assignee: None,
        task: None,
        proof: None,
        blocked_by: None,
        ready: false,
    };
    stage.shell.commands([
        UiCommand::SetChannels(vec![ChannelSummary {
            id: "c1".into(),
            slug: "general".into(),
            title: "General".into(),
            coordinator_id: "cg".into(),
            ..ChannelSummary::default()
        }]),
        UiCommand::ShowMessage(MessageData::new(MessageRole::User, "ship the notes")),
        UiCommand::ShowTool(ToolData {
            id: "p1".into(),
            name: "create_plan".into(),
            args: PLAN.into(),
        }),
        UiCommand::CompleteTool {
            id: "p1".into(),
            result: "Plan saved".into(),
            success: true,
        },
        UiCommand::SetTodos(vec![todo("parse", "Parse"), todo("tag", "Tag it")]),
    ]);
    stage.draw();
    stage.draw();
    stage
}

fn right_click(stage: &mut Stage, at: Point) {
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Right, true, stage.now);
    stage.shell.button(MouseButton::Right, false, stage.now);
    stage.draw();
}

#[test]
fn a_right_click_on_a_sent_message_offers_send_to_channel() {
    let mut stage = sendable();
    let text = spot(&stage, |hit| matches!(hit, ChatHit::Text { .. }));
    right_click(&mut stage, text);
    let shown = stage.shell.text();
    assert!(shown.contains(" Send to channel "), "{shown}");
}

#[test]
fn a_right_click_on_a_sent_message_offers_reply_first() {
    let mut stage = sendable();
    let text = spot(&stage, |hit| matches!(hit, ChatHit::Text { .. }));
    right_click(&mut stage, text);
    let shown = stage.shell.text();
    let reply = row_of(&stage, " Reply ");
    let send = row_of(&stage, " Send to channel ");
    assert!(reply < send, "Reply comes first:\n{shown}");
    let item = cell_of(&stage, "Reply").expect("the item is drawn");
    click_over_lists(&mut stage, item);
    let shown = stage.shell.text();
    assert!(shown.contains("Replying to"), "the card:\n{shown}");
}

#[test]
fn a_right_click_on_a_plan_cards_todo_opens_its_menu_and_a_click_still_opens_the_plan() {
    let mut stage = sendable();
    let todo = spot(&stage, |hit| {
        matches!(hit, ChatHit::PlanTodo { index: 1, .. })
    });
    let hit = ChatHit::PlanTodo { block: 3, index: 1 };
    assert_eq!(hit.action(), Some(ChatAction::OpenPlan { block: 3 }));
    right_click(&mut stage, todo);
    let shown = stage.shell.text();
    assert!(shown.contains(" Send to channel "), "{shown}");
}
