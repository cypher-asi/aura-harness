//! A `#` channel mention in the chat: drawn as its `#slug` alone, a link
//! the pointer underlines and a click follows to its channel, by the id
//! the mention holds; one whose channel is gone says so and opens
//! nothing. The chat a front end draws itself links it the same way.

use super::*;
use crate::components::{Message, MessageRole};
use crate::events::{ChannelSummary, UiCommand, UiEvent};
use crate::view::chat::ChatAction;
use crossterm::event::{MouseButton, MouseEventKind};
use tokio::sync::mpsc;

const WIDTH: u16 = 160;

/// `#zode` as a sent message holds it.
const ZODE: &str = "[#zode](aura-channel:c1 \"Zode release\")";

/// A chat with `#zode` (`c1`) listed whose message the user sent says
/// `text`, and what the app sends.
fn chat(text: &str) -> (crate::App, mpsc::Receiver<UiEvent>) {
    let (tx, rx) = mpsc::channel(64);
    let mut app = crate::App::new().with_event_sender(tx);
    app.process_command(UiCommand::SetChannels(vec![ChannelSummary {
        id: "c1".to_string(),
        slug: "zode".to_string(),
        title: "Zode release".to_string(),
        coordinator_id: "co".to_string(),
        ..ChannelSummary::default()
    }]));
    app.add_message(Message::new(MessageRole::User, text));
    (app, rx)
}

/// Where `needle` is drawn on the row holding `lead`, after it.
fn cell_after(buffer: &ratatui::buffer::Buffer, lead: &str, needle: &str) -> (u16, u16) {
    let row = row_of(buffer, lead);
    let (start, _) = find_cell(buffer, row, lead).expect("the lead");
    let (at, _) = find_cell(buffer, row, needle).expect("the needle");
    assert!(at >= start, "{needle} after {lead}");
    (at, row)
}

fn opened_channels(rx: &mut mpsc::Receiver<UiEvent>) -> Vec<String> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            UiEvent::OpenChannel(id) => Some(id),
            _ => None,
        })
        .collect()
}

#[test]
fn a_mention_shows_its_slug_as_a_link_and_none_of_its_markdown() {
    let (mut app, _rx) = chat(&format!("look in {ZODE} today"));
    let buffer = render_buffer(&mut app, WIDTH);
    let row = row_of(&buffer, "look in #zode today");
    let text: String = (0..WIDTH).map(|x| buffer[(x, row)].symbol()).collect();
    assert!(!text.contains("aura-channel"), "{text}");
    assert!(!text.contains("Zode release"), "{text}");
    let (x, y) = cell_after(&buffer, "look in ", "#zode");
    assert_eq!(buffer[(x, y)].fg, test_theme().colors.muted, "link gray");
    assert!(!buffer[(x, y)].modifier.contains(Modifier::UNDERLINED));
    mouse_at(&mut app, MouseEventKind::Moved, (x + 1, y));
    assert!(app.hovers_link());
    let buffer = render_buffer(&mut app, WIDTH);
    for column in x..x + 5 {
        assert!(buffer[(column, y)].modifier.contains(Modifier::UNDERLINED));
    }
}

#[test]
fn clicking_a_mention_opens_its_channel_and_no_browser() {
    let (mut app, mut rx) = chat(&format!("look in {ZODE} today"));
    let buffer = render_buffer(&mut app, WIDTH);
    let at = cell_after(&buffer, "look in ", "#zode");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
    assert_eq!(opened_channels(&mut rx), ["c1"]);
    assert!(app.opened_links().is_empty(), "never the system's opener");
}

#[test]
fn a_mention_of_a_channel_gone_shows_its_slug_and_a_click_only_says_so() {
    let gone = "[#gone](aura-channel:c9 \"Gone\")";
    let (mut app, mut rx) = chat(&format!("was in {gone} once"));
    let buffer = render_buffer(&mut app, WIDTH);
    let at = cell_after(&buffer, "was in ", "#gone");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(&mut app, MouseEventKind::Up(MouseButton::Left), at);
    assert!(opened_channels(&mut rx).is_empty(), "nothing opens");
    let (notice, _) = app.notification().expect("a notice");
    assert!(notice.contains("no longer here"), "{notice}");
    assert!(app.opened_links().is_empty());
}

#[test]
fn the_chat_a_front_end_draws_links_the_mention_to_its_channel() {
    let (mut app, mut rx) = chat(&format!("look in {ZODE} today"));
    app.set_host_chat(true);
    render_buffer(&mut app, WIDTH);
    let (block, link) = (app.chat_view().expect("handed over").doc.blocks.iter())
        .find_map(|block| {
            let link = (block.links.iter()).position(|url| url.as_ref() == "aura-channel:c1")?;
            Some((block.id, link))
        })
        .expect("a block links to the channel");
    assert!(app.chat_action(ChatAction::OpenLink { block, link }));
    assert_eq!(opened_channels(&mut rx), ["c1"]);
}
