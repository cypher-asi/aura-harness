//! Only the newest plan card of a chat starts open; every earlier one
//! starts folded, and a new plan folds the one before it. A card the user
//! folded or opened stays so. This holds in an agent's chat, the
//! channel's chat and a member's chat, and the grid folds a card from its
//! chevron while the rest of the card still opens the plan.

use super::*;
use crate::app::Dialog;
use crate::components::PLAN_TOOL;
use crate::events::{ChannelCommand, ChannelPostAuthor, ChannelPostView, ToolData};
use crate::view::chat::{ChatAction, Element};

/// Show a saved `create_plan` call `tool_id` named `name`, whose one
/// to-do is `todo`, in the chat on screen; returns its message's id.
fn show_plan_as(app: &mut App, tool_id: &str, name: &str, todo: &str) -> u64 {
    let args = format!(
        r#"{{"name":"{name}","overview":"Why {name}.","todos":[{{"id":"a","content":"{todo}"}}]}}"#
    );
    app.process_command(UiCommand::ShowTool(ToolData {
        id: tool_id.to_string(),
        name: PLAN_TOOL.to_string(),
        args,
    }));
    app.process_command(UiCommand::CompleteTool {
        id: tool_id.to_string(),
        result: format!("Plan saved: .aura/plans/{tool_id}.plan.md"),
        success: true,
    });
    (app.messages.iter().rev())
        .find(|m| matches!(m.activity_step(), Some(Activity::Tool(step)) if step.name == PLAN_TOOL))
        .map(|m| m.version().0)
        .expect("the call is in the chat")
}

/// The plan cards of the chat handed over to the front end, by title,
/// and whether each is open, drawing it first; none when the chat shows
/// no conversation to hand over.
fn cards(app: &mut App) -> Vec<(String, bool)> {
    app.set_host_chat(true);
    drawn_text(app);
    let Some(view) = app.chat_view() else {
        return Vec::new();
    };
    (view.doc.blocks.iter())
        .flat_map(|block| block.elements.iter())
        .filter_map(|element| match element {
            Element::PlanCard(card) => Some((card.title.clone(), card.open)),
            _ => None,
        })
        .collect()
}

fn card(title: &str, open: bool) -> (String, bool) {
    (title.to_string(), open)
}

/// An app whose chat shows two plans, and their ids, oldest first.
fn two_plans() -> (App, u64, u64) {
    let mut app = App::new();
    submit(&mut app, "plan it");
    let first = show_plan_as(&mut app, "p1", "First plan", "Todo one");
    let second = show_plan_as(&mut app, "p2", "Second plan", "Todo two");
    (app, first, second)
}

#[test]
fn only_the_newest_plan_starts_open() {
    let (mut app, _, _) = two_plans();
    let shown = drawn_text(&mut app);
    assert!(shown.contains("Todo two"), "{shown}");
    assert!(shown.contains("Why Second plan."), "{shown}");
    assert!(
        !shown.contains("Todo one"),
        "the older one is folded: {shown}"
    );
    assert_eq!(
        cards(&mut app),
        [card("First plan", false), card("Second plan", true)]
    );
}

#[test]
fn a_new_plan_folds_the_one_before_it() {
    let (mut app, _, _) = two_plans();
    drawn_text(&mut app);
    show_plan_as(&mut app, "p3", "Third plan", "Todo three");
    let shown = drawn_text(&mut app);
    assert!(!shown.contains("Todo two"), "{shown}");
    assert!(shown.contains("Todo three"), "{shown}");
    assert_eq!(
        cards(&mut app),
        [
            card("First plan", false),
            card("Second plan", false),
            card("Third plan", true)
        ]
    );
}

#[test]
fn an_older_card_folded_can_be_opened_and_folded_again() {
    let (mut app, first, _) = two_plans();
    cards(&mut app);
    assert!(app.chat_action(ChatAction::TogglePlan { block: first }));
    assert_eq!(
        cards(&mut app),
        [card("First plan", true), card("Second plan", true)]
    );
    assert!(app.chat_action(ChatAction::TogglePlan { block: first }));
    assert_eq!(cards(&mut app)[0], card("First plan", false));
}

#[test]
fn the_users_own_choice_outlasts_a_new_plan() {
    let (mut app, first, second) = two_plans();
    cards(&mut app);
    assert!(app.chat_action(ChatAction::TogglePlan { block: first }));
    assert!(app.chat_action(ChatAction::TogglePlan { block: second }));
    assert_eq!(
        cards(&mut app),
        [card("First plan", true), card("Second plan", false)],
        "the newest folded by hand stays folded"
    );
    show_plan_as(&mut app, "p3", "Third plan", "Todo three");
    assert_eq!(
        cards(&mut app),
        [
            card("First plan", true),
            card("Second plan", false),
            card("Third plan", true)
        ],
        "an older one opened by hand stays open"
    );
}

#[test]
fn toggling_what_is_no_plan_card_does_nothing() {
    let (mut app, first, _) = two_plans();
    cards(&mut app);
    assert!(!app.chat_action(ChatAction::TogglePlan {
        block: first + 1000
    }));
    assert!(app.chat.plan_open.is_empty());
}

#[test]
fn in_the_channels_chat_only_the_newest_plan_starts_open() {
    let (_dir, mut app) = app_in_channel("co");
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts: vec![ChannelPostView {
            seq: 1,
            author: ChannelPostAuthor::User,
            text: "@RE36 look".to_string(),
            at_ms: 1,
            ..ChannelPostView::default()
        }],
    }));
    show_plan_as(&mut app, "p1", "First plan", "Todo one");
    show_plan_as(&mut app, "p2", "Second plan", "Todo two");
    assert_eq!(
        cards(&mut app),
        [card("First plan", false), card("Second plan", true)]
    );
}

#[test]
fn in_a_members_chat_only_the_newest_plan_starts_open_and_choices_stay_with_it() {
    let (_dir, mut app) = app_in_channel("co");
    app.open_channel_member(1);
    // The session confirms the switch the member's row asked for.
    app.process_command(UiCommand::SetActiveAgent("re".to_string()));
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("re"));
    let first = show_plan_as(&mut app, "p1", "First plan", "Todo one");
    show_plan_as(&mut app, "p2", "Second plan", "Todo two");
    assert_eq!(
        cards(&mut app),
        [card("First plan", false), card("Second plan", true)]
    );
    assert!(app.chat_action(ChatAction::TogglePlan { block: first }));

    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    assert_eq!(cards(&mut app), [], "the coordinator's chat has none");
    app.process_command(UiCommand::SetActiveAgent("re".to_string()));
    assert_eq!(
        cards(&mut app),
        [card("First plan", true), card("Second plan", true)],
        "the member's choice came back with its chat"
    );
}

#[test]
fn a_click_on_the_chevron_folds_the_card_and_one_on_its_title_opens_the_plan() {
    let (mut app, _, _) = two_plans();
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
    draw(&mut app, &mut terminal);
    let (_, row) = cell_of(&terminal, "Second plan").expect("the card is drawn");
    let text = app.areas.chat_text.expect("the chat is drawn");
    click_at(&mut app, (text.right() - 2, row));
    assert_eq!(app.dialog(), None, "the chevron opens no dialog");
    draw(&mut app, &mut terminal);
    assert!(cell_of(&terminal, "Todo two").is_none(), "folded");

    let (_, row) = cell_of(&terminal, "First plan").expect("the card is drawn");
    click_at(&mut app, (text.right() - 1, row));
    draw(&mut app, &mut terminal);
    assert!(cell_of(&terminal, "Todo one").is_some(), "opened");

    let at = cell_of(&terminal, "Second plan").unwrap();
    click_at(&mut app, at);
    assert_eq!(app.dialog(), Some(Dialog::Plan), "the title opens the plan");
}
