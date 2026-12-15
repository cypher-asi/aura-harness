use super::channel_member_chat::app_in_channel_with_events;
use super::*;
use crate::events::ChannelCommand;

type Screen = ratatui::Terminal<ratatui::backend::TestBackend>;

fn screen() -> Screen {
    ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap()
}

/// The whole history of `agent`: `count` replies.
fn load_replies(app: &mut App, agent: &str, count: usize) {
    let history = (0..count)
        .map(|i| MessageData::new(MessageRole::Assistant, format!("{agent} reply {i}")))
        .collect();
    app.process_command(for_agent(agent, UiCommand::LoadConversation(history)));
}

/// A reply `agent` streams, on screen or not.
fn stream_reply(app: &mut App, agent: &str, text: &str) {
    for command in [
        UiCommand::TurnStarted { prompt: None },
        UiCommand::StartStreaming,
        UiCommand::AppendText(text.to_string()),
        UiCommand::FinishStreaming,
        UiCommand::Complete,
    ] {
        app.process_command(for_agent(agent, command));
    }
}

/// `count` posts in `#zode`, which its chat shows among its
/// coordinator's messages.
fn post_in_zode(app: &mut App, count: u64) {
    use crate::events::{ChannelPostAuthor, ChannelPostView};
    let posts = (1..=count)
        .map(|seq| ChannelPostView {
            seq,
            author: ChannelPostAuthor::User,
            text: format!("post {seq}"),
            at_ms: seq,
            ..ChannelPostView::default()
        })
        .collect();
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts,
    }));
}

/// Scroll the chat `rows` up, as the wheel over it does, and draw it.
fn scroll_chat_up(app: &mut App, screen: &mut Screen, rows: usize) {
    app.scroll_up(rows);
    draw(app, screen);
}

/// Bring `tab` to the front, as clicking it does, and draw what it shows.
/// What it asks of the session is dropped, so the requests never pile up.
fn show_app(app: &mut App, rx: &mut mpsc::Receiver<UiEvent>, screen: &mut Screen, tab: AgentsTab) {
    app.show_agents_tab(tab);
    assert_eq!(app.agents_tab(), tab);
    while rx.try_recv().is_ok() {}
    draw(app, screen);
}

/// `#zode`, coordinated by `bb`, open in CHANNELS with the chat scrolled
/// up 6 rows; `aa`, which PROJECTS shows, is not in it.
fn channel_of_bb_scrolled_up() -> (App, mpsc::Receiver<UiEvent>, Screen) {
    let (mut app, mut rx) = app_with_agents();
    load_replies(&mut app, "aa", 30);
    load_replies(&mut app, "bb", 40);
    app.process_command(UiCommand::SetChannels(vec![zode("bb")]));
    let mut screen = screen();
    show_app(&mut app, &mut rx, &mut screen, AgentsTab::Channels);
    assert_eq!(app.active_agent_id(), "bb");
    scroll_chat_up(&mut app, &mut screen, 6);
    (app, rx, screen)
}

#[test]
fn scrolling_the_coordinator_in_the_agents_app_leaves_its_channel_where_it_was() {
    // `#zode` is coordinated by `co`, an instance of `coordinator`, which
    // AGENTS shows.
    let (mut app, mut rx) = app_with_agents();
    app.process_command(UiCommand::SetAgentDefinitions(vec![
        crate::events::AgentDefinitionSummary {
            name: "coordinator".to_string(),
            ..Default::default()
        },
    ]));
    let coordinator = crate::events::AgentSummary {
        definition: Some("coordinator".to_string()),
        ..agent("co", "Coordinator")
    };
    app.process_command(UiCommand::SetChannels(vec![
        crate::events::ChannelSummary {
            members: vec![coordinator],
            ..zode("co")
        },
    ]));
    load_replies(&mut app, "co", 40);
    post_in_zode(&mut app, 20);
    let mut screen = screen();
    show_app(&mut app, &mut rx, &mut screen, AgentsTab::Channels);
    assert_eq!(app.active_agent_id(), "co");
    scroll_chat_up(&mut app, &mut screen, 6);
    assert_eq!(app.scroll_offset(), 6);

    show_app(&mut app, &mut rx, &mut screen, AgentsTab::Roster);
    assert_eq!(app.active_agent_id(), "co");
    assert_eq!(app.scroll_offset(), 0, "co's own chat is at its bottom");
    scroll_chat_up(&mut app, &mut screen, 12);

    show_app(&mut app, &mut rx, &mut screen, AgentsTab::Channels);
    assert_eq!(app.scroll_offset(), 6, "the channel is where it was left");
    scroll_chat_up(&mut app, &mut screen, 3);

    show_app(&mut app, &mut rx, &mut screen, AgentsTab::Roster);
    assert_eq!(app.scroll_offset(), 12, "and co's own chat where it was");
}

#[test]
fn visiting_another_agent_leaves_the_channel_where_it_was() {
    let (mut app, mut rx, mut screen) = channel_of_bb_scrolled_up();

    show_app(&mut app, &mut rx, &mut screen, AgentsTab::Projects);
    assert_eq!(app.active_agent_id(), "aa");
    scroll_chat_up(&mut app, &mut screen, 4);

    show_app(&mut app, &mut rx, &mut screen, AgentsTab::Channels);
    assert_eq!(app.active_agent_id(), "bb");
    assert_eq!(app.scroll_offset(), 6, "the channel is where it was left");

    show_app(&mut app, &mut rx, &mut screen, AgentsTab::Projects);
    assert_eq!(app.scroll_offset(), 4, "and aa where it was");
}

#[test]
fn replies_while_away_leave_the_same_lines_of_the_channel_on_screen() {
    let (mut app, mut rx, mut screen) = channel_of_bb_scrolled_up();
    let first = app.chat.first_line;

    show_app(&mut app, &mut rx, &mut screen, AgentsTab::Projects);
    stream_reply(&mut app, "bb", "done while away");

    show_app(&mut app, &mut rx, &mut screen, AgentsTab::Channels);
    assert_eq!(app.chat.first_line, first, "the same lines on screen");
    assert!(app.scroll_offset() > 6, "the reply came in below them");
}

#[test]
fn a_members_chat_leaves_the_channel_where_it_was() {
    let (_dir, mut app, mut rx) = app_in_channel_with_events("co");
    load_replies(&mut app, "co", 40);
    load_replies(&mut app, "re", 10);
    let mut screen = screen();
    draw(&mut app, &mut screen);
    scroll_chat_up(&mut app, &mut screen, 6);

    app.open_channel_member(1);
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("re"));
    draw(&mut app, &mut screen);
    app.close_member_chat();
    while rx.try_recv().is_ok() {}
    assert_eq!(app.active_agent_id(), "co");
    draw(&mut app, &mut screen);
    assert_eq!(app.scroll_offset(), 6, "the channel is where it was left");
}

/// Where the block keyed `key` starts in the chat on screen, its gap
/// above it counted.
fn gap_row_of(app: &App, key: u64) -> Option<usize> {
    let (row, _) = app.chat.chat_lines.row_of(key, 1)?;
    Some(row - 1)
}

#[test]
fn a_message_routed_to_a_member_comes_to_the_top_once_its_post_shows() {
    use crate::events::{ChannelPostAuthor, ChannelPostView};
    let (_dir, mut app, _rx) = app_in_channel_with_events("co");
    load_replies(&mut app, "co", 40);
    let mut screen = screen();
    draw(&mut app, &mut screen);
    type_keys(&mut app, "@RE36 look");
    app.handle_key(KeyEvent::from(KeyCode::Enter));
    draw(&mut app, &mut screen);
    assert_eq!(app.scroll_offset(), 0, "at the end until the post shows");

    let at_ms = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap() + 60_000;
    let sent = ChannelPostView {
        seq: 1,
        author: ChannelPostAuthor::User,
        text: "@RE36 look".to_string(),
        at_ms,
        ..ChannelPostView::default()
    };
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts: vec![sent.clone()],
    }));
    draw(&mut app, &mut screen);
    let key = crate::renderer::post_block_key(1);
    assert_eq!(Some(app.chat.first_line), gap_row_of(&app, key), "on top");

    // RE36's answer, posted in the channel, comes in below it.
    let answer = ChannelPostView {
        seq: 2,
        author: ChannelPostAuthor::Agent {
            code: Some("RE36".to_string()),
            name: "Reviewer".to_string(),
            id: "re".to_string(),
        },
        text: "looking".to_string(),
        at_ms: at_ms + 1,
        ..ChannelPostView::default()
    };
    let first = app.chat.first_line;
    app.process_command(UiCommand::Channel(ChannelCommand::SetPosts {
        channel_id: "c1".to_string(),
        posts: vec![sent, answer],
    }));
    draw(&mut app, &mut screen);
    assert_eq!(app.chat.first_line, first, "the message stays on top");
}

/// The rows of the chat's body as drawn on `screen`, within its text
/// column, the first of them the body's first.
fn body_text(app: &App, screen: &Screen) -> Vec<String> {
    let text = app.areas.chat_text.expect("the chat is drawn");
    let buffer = screen.backend().buffer();
    (text.y..text.bottom())
        .map(|y| {
            (text.x..text.right())
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect()
}

/// The first row of `body` with `needle` on it.
fn row_with(body: &[String], needle: &str) -> usize {
    body.iter()
        .position(|row| row.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} not in:\n{}", body.join("\n")))
}

/// The chat on screen in `#zode`, `agent`'s, with 40 replies: scrolled to
/// the top a blank row heads it, then the first reply's header and text.
fn assert_gap_at_the_top(active: &str) {
    let (_dir, mut app, _rx) = app_in_channel_with_events(active);
    load_replies(&mut app, active, 40);
    let mut screen = screen();
    draw(&mut app, &mut screen);
    app.scroll_chat_to_top();
    draw(&mut app, &mut screen);
    let body = body_text(&app, &screen);
    let shown = body.join("\n");
    assert!(body[0].trim().is_empty(), "a gap at the top:\n{shown}");
    assert!(!body[1].trim().is_empty(), "the header under it:\n{shown}");
    assert_eq!(row_with(&body, &format!("{active} reply 0")), 2, "{shown}");

    // Scrolled partway, the text runs up to the header's edge.
    app.scroll_down(1);
    draw(&mut app, &mut screen);
    let body = body_text(&app, &screen);
    assert!(!body[0].trim().is_empty(), "{}", body.join("\n"));
}

#[test]
fn the_channel_chat_has_a_gap_at_its_top() {
    assert_gap_at_the_top("co");
}

#[test]
fn a_members_chat_has_a_gap_at_its_top() {
    assert_gap_at_the_top("re");
}

/// In `#zode`, with `active`'s chat on screen and 40 replies in it,
/// scrolled up: a message sent comes to the top, a gap over it.
fn assert_sent_comes_to_the_top(active: &str) {
    let (_dir, mut app, _rx) = app_in_channel_with_events(active);
    load_replies(&mut app, active, 40);
    let mut screen = screen();
    draw(&mut app, &mut screen);
    scroll_chat_up(&mut app, &mut screen, 9);
    type_keys(&mut app, "look again");
    app.handle_key(KeyEvent::from(KeyCode::Enter));
    draw(&mut app, &mut screen);
    let body = body_text(&app, &screen);
    let shown = body.join("\n");
    assert!(body[0].trim().is_empty(), "a gap over it:\n{shown}");
    let sent = row_with(&body, "look again");
    assert!(sent <= 3, "the message heads the view:\n{shown}");
    assert!(
        !body[1].trim().is_empty() && body[1..sent].iter().all(|row| !row.contains("reply")),
        "nothing of the history between:\n{shown}"
    );
    let key = app.chat.chat_lines.last_user_block().expect("sent");
    assert_eq!(Some(app.chat.first_line), gap_row_of(&app, key), "held");
}

#[test]
fn a_message_sent_in_the_channel_chat_comes_to_the_top() {
    assert_sent_comes_to_the_top("co");
}

#[test]
fn a_message_sent_in_a_members_chat_comes_to_the_top() {
    let (_dir, app, _rx) = app_in_channel_with_events("re");
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("re"));
    assert_sent_comes_to_the_top("re");
}
