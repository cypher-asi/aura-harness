//! What the chat body says while it waits for its history, and once it
//! has none: nothing for a moment, a subtle line, then what it waits for
//! and since when; an empty chat says so unless a channel's welcome does.

use super::*;
use crate::app::{EMPTY_CHAT, LOADING, LOADING_HISTORY, RECONNECTING, RESTORING, STARTING};
use crate::events::StartStep;
use crossterm::event::{KeyCode, KeyEvent};
use std::time::Duration;

/// `app_with_agents`, startup done, with `bb`'s chat asked for: its
/// history not here yet.
fn switching() -> App {
    let (mut app, _rx) = app_with_agents();
    app.process_command(UiCommand::StartupDone);
    app.handle_command("/agent 2");
    app
}

/// The frame drawn `ms` into the chat's wait, on a held clock.
fn waited(app: &mut App, ms: u64) -> String {
    app.hold_frame_time();
    app.wait_for_chat_since(Duration::from_millis(ms));
    drawn_text(app)
}

#[test]
fn an_instant_load_shows_nothing() {
    let mut app = switching();
    let text = waited(&mut app, 0);
    assert!(
        !text.contains(LOADING) && !text.contains(LOADING_HISTORY),
        "{text}"
    );
    assert!(!text.contains(EMPTY_CHAT), "{text}");
}

#[test]
fn a_short_load_shows_a_subtle_spinner() {
    let mut app = switching();
    let text = waited(&mut app, 400);
    let line = text.lines().find(|l| l.contains(LOADING)).expect(LOADING);
    let spun = line.contains(app.spinner_char());
    assert!(spun, "{line}");
    assert!(!text.contains(LOADING_HISTORY), "not yet the long state");
}

#[test]
fn a_long_load_says_what_it_waits_for_and_since_when() {
    let mut app = switching();
    let text = waited(&mut app, 3_000);
    let line = text
        .lines()
        .find(|l| l.contains(LOADING_HISTORY))
        .expect("stage");
    assert!(line.contains("· 3s"), "{line}");
}

#[test]
fn a_long_load_names_the_cloud_machine_or_the_restore() {
    let mut app = switching();
    let mut agents = app.agents().to_vec();
    agents[1].reconnecting = true;
    agents[1].start_step = Some(StartStep {
        label: "Opening the turn's stream".to_string(),
        ..StartStep::default()
    });
    app.process_command(UiCommand::SetAgents(agents.clone()));
    assert!(waited(&mut app, 2_000).contains(RECONNECTING));
    let stage = match app.chat_wait() {
        Some(crate::app::ChatWaiting::Long { stage, .. }) => stage,
        other => panic!("{other:?}"),
    };
    let with_step = format!("{RECONNECTING} · Opening the turn's stream");
    assert_eq!(stage, with_step, "with its step");

    agents[1].reconnecting = false;
    agents[1].starting = true;
    agents[1].start_step = None;
    app.process_command(UiCommand::SetAgents(agents));
    assert!(waited(&mut app, 2_000).contains(STARTING));

    // Before the session's startup is done, a plain wait is its restore.
    let (mut app, _rx) = app_with_agents();
    app.handle_command("/agent 2");
    assert!(waited(&mut app, 2_000).contains(RESTORING));
}

#[test]
fn an_empty_chat_says_so_and_one_with_messages_does_not() {
    let mut app = switching();
    load_chat_of(&mut app, "bb", "");
    app.process_command(UiCommand::ForAgent {
        agent_id: "bb".to_string(),
        command: Box::new(UiCommand::LoadConversation(Vec::new())),
    });
    assert!(drawn_text(&mut app).contains(EMPTY_CHAT));

    load_chat_of(&mut app, "bb", "bb's history");
    let text = drawn_text(&mut app);
    assert!(
        text.contains("bb's history") && !text.contains(EMPTY_CHAT),
        "{text}"
    );
}

#[test]
fn an_empty_channel_shows_its_welcome_alone() {
    let (_dir, mut app, _rx) = super::channel_member_chat::app_in_channel_with_events("co");
    let text = drawn_text(&mut app);
    assert!(
        !text.contains(EMPTY_CHAT),
        "the welcome, not the empty line:\n{text}"
    );
}

#[test]
fn a_running_turn_on_an_empty_chat_shows_its_working_line_instead() {
    let mut app = switching();
    app.process_command(UiCommand::ForAgent {
        agent_id: "bb".to_string(),
        command: Box::new(UiCommand::LoadConversation(Vec::new())),
    });
    app.process_command(UiCommand::StartThinking);
    let text = drawn_text(&mut app);
    assert!(!text.contains(EMPTY_CHAT), "{text}");
}

#[test]
fn typing_works_while_the_chat_loads() {
    let mut app = switching();
    waited(&mut app, 3_000);
    for c in "hi".chars() {
        app.handle_key(KeyEvent::from(KeyCode::Char(c)));
    }
    assert_eq!(app.input.text, "hi");
    assert!(drawn_text(&mut app).contains("hi"));
}

#[test]
fn frames_keep_coming_while_the_chat_loads_and_stop_once_it_has() {
    let mut app = switching();
    waited(&mut app, 400);
    assert!(app.animating(), "the spinner and its time move");
    load_chat_of(&mut app, "bb", "bb's history");
    assert!(
        !app.chat_loading() && app.chat_wait().is_none(),
        "loading stops counting"
    );
    // A chat that loaded at once has no fade-in either: nothing moves.
    let (mut app, _rx) = app_with_agents();
    app.process_command(UiCommand::StartupDone);
    app.handle_command("/agent 2");
    load_chat_of(&mut app, "bb", "bb's history");
    drawn_text(&mut app);
    assert!(!app.animating(), "an idle chat costs nothing");
}

#[test]
fn a_held_wait_shows_nothing_however_long_and_its_chat_comes_without_a_fade() {
    let mut app = switching();
    app.hold_loading_waits();
    let text = waited(&mut app, 3_000);
    assert!(
        !text.contains(LOADING) && !text.contains(LOADING_HISTORY),
        "{text}"
    );
    assert!(!app.chat_loading_shown());
    load_chat_of(&mut app, "bb", "bb's history");
    assert!(app.chat_fading().is_none(), "shown as it is");
    assert!(drawn_text(&mut app).contains("bb's history"));
}

#[test]
fn the_wait_starts_with_the_first_frame_that_draws_it_on_the_frame_clock() {
    let t0 = std::time::Instant::now();
    let mut app = switching();
    // The first frame comes long after the switch, as on a busy machine.
    app.set_frame_time(Some(t0 + Duration::from_secs(10)));
    let first = drawn_text(&mut app);
    assert!(!first.contains(LOADING), "{first}");
    assert_eq!(drawn_text(&mut app), first, "the same time, the same frame");

    let delay = crate::app::run_log::LOADING_DELAY;
    app.set_frame_time(Some(t0 + Duration::from_secs(10) + delay));
    let text = drawn_text(&mut app);
    assert!(text.contains(LOADING), "{text}");
}
