//! `#` channel mentions in the composer: `#` opens the `@` picker on the
//! channels, a pick goes in as `#slug` and is sent as a token holding
//! the channel's id; a `#` typed without a pick stays as typed.

use super::*;
use crate::events::ChannelSummary;

/// What `#zode`, picked, is sent as.
const ZODE: &str = "[#zode](aura-channel:c1 \"Zode release\")";

fn channel(id: &str, slug: &str, title: &str) -> ChannelSummary {
    ChannelSummary {
        id: id.to_string(),
        slug: slug.to_string(),
        title: title.to_string(),
        coordinator_id: format!("co-{id}"),
        ..ChannelSummary::default()
    }
}

/// Agents `aa` (on screen) and `bb`, and channels `#zode` (`c1`) and
/// `#ops` (`c2`), listed in that order.
fn app_with_channels() -> (App, mpsc::Receiver<UiEvent>) {
    // Room for what switching agents asks for: a full channel drops it.
    let (tx, rx) = mpsc::channel(64);
    let mut app = App::new().with_event_sender(tx);
    app.process_command(UiCommand::SetAgents(vec![
        agent("aa", "Terminal Agent"),
        agent("bb", "Researcher"),
    ]));
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    app.process_command(UiCommand::SetChannels(vec![
        channel("c1", "zode", "Zode release"),
        channel("c2", "ops", "Night ops"),
    ]));
    (app, rx)
}

/// The text of each message sent since the last call.
fn sent(rx: &mut mpsc::Receiver<UiEvent>) -> Vec<String> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            UiEvent::UserMessage { text, .. } => Some(text),
            _ => None,
        })
        .collect()
}

#[test]
fn hash_lists_the_channels_and_enter_inserts_the_one_picked() {
    let (mut app, mut rx) = app_with_channels();
    type_keys(&mut app, "ask in #");
    assert_eq!(mention_paths(&app), ["zode", "ops"], "every channel");
    type_keys(&mut app, "zo");
    assert_eq!(mention_paths(&app), ["zode"]);
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.input(), "ask in #zode ");
    assert!(app.mention_matches().is_empty(), "inserting closes it");
    type_keys(&mut app, "today");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(sent(&mut rx), [format!("ask in {ZODE} today")]);
    assert!(app.channel_picks().is_empty(), "sending forgets the picks");
}

#[test]
fn down_and_tab_insert_the_highlighted_channel() {
    let (mut app, _rx) = app_with_channels();
    type_keys(&mut app, "#");
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Tab));
    assert_eq!(app.input(), "#ops ");
    assert!(
        app.mention_matches().is_empty(),
        "a channel has nothing inside"
    );
    let picked: Vec<&str> = (app.channel_picks().iter())
        .map(|pick| pick.id.as_str())
        .collect();
    assert_eq!(picked, ["c2"]);
}

#[test]
fn esc_closes_the_channel_picker_for_that_word_and_it_stays_text() {
    let (mut app, mut rx) = app_with_channels();
    type_keys(&mut app, "#zo");
    app.handle_key(key(KeyCode::Esc));
    assert!(app.mention_matches().is_empty());
    type_keys(&mut app, "de");
    assert!(app.mention_matches().is_empty(), "same word stays closed");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(sent(&mut rx), ["#zode"], "never picked, plain text");
}

#[test]
fn issue_numbers_headings_and_unpicked_slugs_are_sent_as_typed() {
    let (mut app, mut rx) = app_with_channels();
    type_keys(&mut app, "#1");
    assert!(app.mention_matches().is_empty(), "a number is no channel");
    let typed = "#123 and # Heading and #zode by hand";
    type_keys(&mut app, &typed[2..]);
    assert_eq!(app.input(), typed);
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(sent(&mut rx), [typed]);
}

#[test]
fn a_picked_channel_follows_its_draft_to_another_agent_and_back() {
    let (mut app, mut rx) = app_with_channels();
    type_keys(&mut app, "#zo");
    app.handle_key(key(KeyCode::Enter));
    app.process_command(UiCommand::SetActiveAgent("bb".to_string()));
    assert!(app.channel_picks().is_empty(), "bb's draft has none");
    type_keys(&mut app, "#zode by hand");
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    assert_eq!(app.input(), "#zode ");
    type_keys(&mut app, "now");
    sent(&mut rx);
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(sent(&mut rx), [format!("{ZODE} now")]);
}

#[test]
fn a_slash_command_is_not_rewritten_but_a_plan_request_is() {
    let (mut app, mut rx) = app_with_channels();
    type_keys(&mut app, "/plan tidy #zo");
    app.handle_key(key(KeyCode::Enter));
    app.handle_key(key(KeyCode::Enter));
    let sent = sent(&mut rx);
    assert!(
        sent.iter().any(|text| text.contains(ZODE)),
        "the plan request holds the token: {sent:?}"
    );
}

#[test]
fn the_pointer_highlights_and_picks_a_channel_from_the_picker() {
    let (mut app, _rx) = app_with_channels();
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).expect("backend");
    type_keys(&mut app, "#");
    draw(&mut app, &mut terminal);
    let (x, y) = cell_of(&terminal, "#ops  Night ops").expect("the picker lists #ops");
    let moved = app.handle_mouse(mouse(MouseEventKind::Moved, x, y));
    assert!(moved, "the highlight moved");
    assert_eq!(app.mention_cursor(), 1);
    app.handle_mouse(mouse(MouseEventKind::ScrollUp, x, y));
    assert_eq!(app.mention_cursor(), 0, "the wheel moves the highlight");
    click_at(&mut app, (x, y));
    assert_eq!(app.input(), "#ops ");
    assert!(app.mention_matches().is_empty());
    assert_eq!(app.channel_picks().len(), 1);
}

#[test]
fn the_picker_says_it_lists_channels() {
    let (mut app, _rx) = app_with_channels();
    type_keys(&mut app, "#");
    let screen = drawn_text(&mut app);
    assert!(screen.contains("CHANNELS"), "{screen}");
    assert!(screen.contains("#zode  Zode release"), "{screen}");
}
