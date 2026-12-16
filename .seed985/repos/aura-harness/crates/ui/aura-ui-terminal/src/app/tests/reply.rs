//! Replying to a chat message (`app/reply`): Reply in the chat's menu on
//! a message, the card over the input, its close button, and the quote
//! the next message carries. Cell goldens pin the card over the input,
//! over an open to-do drawer and hosted, and the quote in the chat.

use super::*;
use crate::app::context_menu::{MenuItem, MenuTarget, TextTarget};
use crate::components::{ToolStatus, ToolStep};
use crate::events::{TodoState, TodoView};
use aura_ui::reply::split;
use chrono::{TimeZone, Utc};

/// When every message of these tests was sent, and the clock reads.
const SENT_SECS: i64 = 1_780_000_000;

const SAID: &str = "The merge queue is green; shipping the fix now.\nSecond line.";

fn at(message: Message) -> Message {
    let sent = Utc.timestamp_opt(SENT_SECS, 0).single().expect("a moment");
    message.with_timestamp(sent)
}

/// `aa`'s chat: the user asked, the agent said [`SAID`], took a step and
/// the harness noted something.
fn chat() -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = app_with_agents();
    app.pin_chat_clocks(SENT_SECS + 60);
    app.add_message(at(Message::new(MessageRole::User, "Is it green?")));
    app.add_message(at(Message::new(MessageRole::Assistant, SAID)));
    let step = Activity::Tool(ToolStep {
        id: "t1".to_string(),
        name: "read_file".to_string(),
        args: r#"{"path":"a.txt"}"#.to_string(),
        status: ToolStatus::Success,
        result: Some("ok".to_string()),
        retry: None,
        started: None,
        duration_ms: Some(10),
        diff: None,
        policy: None,
        awaiting_approval: false,
        live: crate::components::LiveOutput::default(),
    });
    app.add_message(at(Message::activity(step, false)));
    app.add_message(at(Message::new(MessageRole::System, "policy: allowed")));
    let _ = drawn_text(&mut app);
    (app, rx)
}

/// The block id of message `index` of the chat.
fn block(app: &App, index: usize) -> u64 {
    app.messages[index].version().0
}

/// The items of the chat's menu opened over the block of message
/// `index`.
fn items_on(app: &mut App, index: usize) -> Vec<MenuItem> {
    let block = block(app, index);
    app.open_chat_text_menu((40, 8), Some(block), None);
    let items = menu_items(app);
    app.close_context_menu();
    items
}

/// `app` with Reply picked on the agent's reply.
fn replying() -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, rx) = chat();
    let reply = block(&app, 1);
    app.open_chat_text_menu((40, 8), Some(reply), None);
    app.pick_menu_item(MenuItem::Reply);
    (app, rx)
}

fn sent_texts(rx: &mut mpsc::Receiver<UiEvent>) -> Vec<(String, bool)> {
    let mut sent = Vec::new();
    while let Ok(event) = rx.try_recv() {
        if let UiEvent::UserMessage { text, shown, .. } = event {
            sent.push((text, shown));
        }
    }
    sent
}

#[test]
fn reply_is_offered_on_messages_only() {
    let (mut app, _rx) = chat();
    let reply_copy = vec![MenuItem::Reply, MenuItem::Copy];
    assert_eq!(items_on(&mut app, 0), reply_copy, "the user's");
    assert_eq!(items_on(&mut app, 1), reply_copy, "the agent's");
    assert_eq!(items_on(&mut app, 2), [MenuItem::Copy], "a step");
    assert_eq!(items_on(&mut app, 3), [MenuItem::Copy], "a notice");
    app.terminal_mode = true;
    let items = items_on(&mut app, 1);
    assert!(!items.contains(&MenuItem::Reply), "TERMINAL: {items:?}");
}

#[test]
fn a_right_click_on_a_message_in_the_grid_offers_reply_with_its_quote() {
    let (mut app, _rx) = chat();
    right_click_on_where(&mut app, "The merge queue is green", |_| true);
    let menu = app.context_menu().expect("the chat's menu");
    assert_eq!(menu.items, [MenuItem::Reply, MenuItem::Copy]);
    let MenuTarget::Text(TextTarget::Chat {
        reply: Some(reply), ..
    }) = &menu.target
    else {
        panic!("a reply in {:?}", menu.target);
    };
    assert_eq!(reply.author, "Terminal Agent");
    assert_eq!(reply.quote, SAID);
    assert_eq!(reply.at.as_deref(), Some("2026-05-28 20:26 UTC"));
}

#[test]
fn a_channel_post_offers_reply_by_its_author() {
    let (_dir, mut app) = app_in_channel("co");
    let post = crate::events::ChannelPostView {
        seq: 1,
        author: crate::events::ChannelPostAuthor::Agent {
            id: "re".to_string(),
            code: Some("RE36".to_string()),
            name: "Reviewer".to_string(),
        },
        text: "the parser is fixed".to_string(),
        at_ms: 1_000,
        reply_to: Some(0),
        ..Default::default()
    };
    app.process_command(UiCommand::Channel(
        crate::events::ChannelCommand::SetPosts {
            channel_id: "c1".to_string(),
            posts: vec![post],
        },
    ));
    let _ = drawn_text(&mut app);
    let reply = app
        .reply_to_block(crate::renderer::post_block_key(1))
        .expect("a post is a message");
    assert_eq!(reply.author, "RE36", "the answer's mark is left out");
    assert_eq!(reply.quote, "the parser is fixed");
}

#[test]
fn picking_reply_shows_the_card_and_enter_sends_the_quote() {
    let (mut app, mut rx) = replying();
    assert!(drawn_text(&mut app).contains("Replying to Terminal Agent"));
    submit(&mut app, "Thanks");
    let sent = sent_texts(&mut rx);
    let [(text, true)] = sent.as_slice() else {
        panic!("one message shown: {sent:?}");
    };
    let replied = split(text).unwrap_or_else(|| panic!("a reply: {text}"));
    assert_eq!(
        (replied.author, replied.body, replied.quote.len()),
        ("Terminal Agent", "Thanks", 2)
    );
    let shown = drawn_text(&mut app);
    assert!(!shown.contains("Replying to"), "the card goes:\n{shown}");
    assert_eq!(app.history().entries().last(), Some("Thanks"));
}

#[test]
fn a_busy_agents_queued_message_carries_the_quote() {
    let (mut app, mut rx) = replying();
    app.chat_state = AppState::Processing;
    submit(&mut app, "later");
    let sent = sent_texts(&mut rx);
    let [(text, false)] = sent.as_slice() else {
        panic!("one message queued: {sent:?}");
    };
    assert_eq!(split(text).map(|r| r.body), Some("later"));
}

#[test]
fn the_close_button_cancels_the_reply() {
    let (mut app, mut rx) = replying();
    let _ = drawn_text(&mut app);
    let close = app.reply.close.expect("the close button drawn");
    click_at(&mut app, (close.x + 1, close.y));
    assert!(app.shown_reply().is_none());
    submit(&mut app, "plain");
    assert_eq!(sent_texts(&mut rx), [("plain".to_string(), true)]);
}

#[test]
fn a_slash_command_keeps_the_card_for_the_next_message() {
    let (mut app, _rx) = replying();
    submit(&mut app, "/no-such-command");
    assert!(app.shown_reply().is_some());
}

#[test]
fn another_agents_chat_neither_shows_nor_sends_the_reply() {
    let (mut app, mut rx) = replying();
    app.process_command(UiCommand::SetActiveAgent("bb".to_string()));
    assert!(!drawn_text(&mut app).contains("Replying to"));
    submit(&mut app, "hi bb");
    assert_eq!(sent_texts(&mut rx), [("hi bb".to_string(), true)]);
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    assert!(
        app.shown_reply().is_some(),
        "back in its chat, it shows again"
    );
}

/// The screen `app` draws, 100 × 30 in `cyber`, against golden `name`.
fn golden(app: &mut App, name: &str) {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).expect("backend");
    draw(app, &mut terminal);
    crate::golden_tests::check_in("reply", name, terminal.backend().buffer());
}

#[test]
fn golden_the_card_over_the_input() {
    let (mut app, _rx) = replying();
    golden(&mut app, "card_over_input");
}

#[test]
fn golden_the_card_over_an_open_todo_drawer() {
    let (mut app, _rx) = replying();
    let todo = |content: &str, state| TodoView {
        content: content.to_string(),
        state,
        id: None,
        assignee: None,
        task: None,
        proof: None,
        blocked_by: None,
        ready: false,
    };
    app.process_command(UiCommand::SetTodos(vec![
        todo("Write the lexer", TodoState::InProgress),
        todo("Run the tests", TodoState::Pending),
    ]));
    assert!(app.todo_drawer_shown());
    golden(&mut app, "card_over_drawer");
    let text = drawn_text(&mut app);
    let row = |needle: &str| text.lines().position(|line| line.contains(needle));
    assert!(
        row("Replying to") < row("TO-DO"),
        "the card is over the drawer:\n{text}"
    );
}

#[test]
fn golden_the_card_hosted() {
    let (mut app, _rx) = replying();
    app.set_host_icons(true);
    golden(&mut app, "card_hosted");
}

#[test]
fn golden_the_quote_of_a_sent_reply_in_the_chat() {
    let (mut app, _rx) = replying();
    submit(&mut app, "Thanks, looks good.");
    if let Some(last) = app.messages.pop_back() {
        app.add_message(at(last));
    }
    golden(&mut app, "quote_in_chat");
    let text = drawn_text(&mut app);
    assert!(text.contains("↩ Terminal Agent · The merge"), "{text}");
    assert!(!text.contains("Replying to"), "{text}");
}
