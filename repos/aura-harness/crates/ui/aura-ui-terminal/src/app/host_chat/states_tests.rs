//! The input handed over in every state of a hosted chat, not only
//! beside a conversation (decision 26 of `docs/desktop-native-chat.md`):
//! a chat with no messages, one waiting for its history, an empty
//! channel's welcome, an app with nothing to show and the TERMINAL tab's
//! prompt. Each takes an input method's composition as a conversation's
//! input does, so the first message is composed as later ones are.

use super::tests::{draw, text_of};
use super::*;
use crate::app::{AgentsTab, ChatTab, PaneTab};
use crate::events::{AgentSummary, ChannelSummary, UiCommand};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::Duration;

const NIHON: &str = "\u{306b}\u{307b}\u{3093}"; // にほん

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
}

/// A chat with no messages yet.
fn empty_chat() -> App {
    App::new()
}

/// A chat waiting for its agent's history.
fn loading() -> App {
    let mut app = App::new();
    app.wait_for_chat_since(Duration::from_secs(5));
    assert!(app.chat_loading());
    app
}

/// An empty channel's welcome: `#zode` open on its coordinator's chat.
fn welcome() -> App {
    let member = |id: &str, name: &str, depth: usize| AgentSummary {
        id: id.to_string(),
        name: name.to_string(),
        depth,
        ..AgentSummary::default()
    };
    let mut app = App::new();
    app.process_command(UiCommand::SetChannels(vec![ChannelSummary {
        id: "c1".to_string(),
        slug: "zode".to_string(),
        title: "Zode release".to_string(),
        description: "Ship it".to_string(),
        coordinator_id: "co".to_string(),
        members: vec![member("co", "Coordinator", 0), member("wk", "Worker", 1)],
        ..ChannelSummary::default()
    }]));
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.open_channel_by_id("c1");
    assert!(app.channel_welcome().is_some());
    app
}

/// An app with nothing to show: INTEGRATIONS, which has no chat.
fn nothing_to_show() -> App {
    let mut app = App::new();
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Integrations));
    assert!(app.app_empty());
    app
}

/// The TERMINAL tab, its prompt inline in the chat panel's body.
fn terminal() -> App {
    let mut app = App::new();
    app.set_shell_prompt("$ ");
    app.select_pane_tab(PaneTab::Chat(ChatTab::Terminal));
    assert!(app.terminal_inline(), "the prompt is in the body");
    app
}

/// A state's name and how to build it.
type State = (&'static str, fn() -> App);

fn states() -> [State; 5] {
    [
        ("no messages", empty_chat),
        ("loading", loading),
        ("welcome", welcome),
        ("nothing to show", nothing_to_show),
        ("terminal", terminal),
    ]
}

/// Whether every cell of `area` is in one of `rects`.
fn covered(rects: &[Rect], area: Rect) -> bool {
    area.positions().all(|at| {
        rects
            .iter()
            .any(|rect| rect.contains(ratatui::layout::Position::new(at.x, at.y)))
    })
}

#[test]
fn every_state_hands_its_input_over_and_takes_a_composition() {
    for (name, state) in states() {
        let mut app = state();
        app.set_host_chat(true);
        typed(&mut app, "hi");
        let buffer = draw(&mut app);
        assert!(app.chat_view().is_none(), "{name}: no conversation");
        let input = app.hosted_input().expect(name).clone();
        assert_eq!(
            input.rows.len(),
            1,
            "{name}: {:?}",
            input
                .rows
                .iter()
                .map(crate::view::chat::InputRow::text)
                .collect::<Vec<_>>()
        );
        assert_eq!(input.rows[0].text(), "hi", "{name}");
        assert_eq!(input.caret, Some((0, 2)), "{name}");
        let screen = text_of(&buffer);
        assert!(
            !screen.contains(" hi "),
            "{name}: its cells are blank\n{screen}"
        );
        if name == "terminal" {
            assert!(
                screen.contains("$ "),
                "the prompt stays in the grid\n{screen}"
            );
        }
        assert!(
            covered(app.input_clip(), input.text),
            "{name}: {:?} not in {:?}",
            input.text,
            app.input_clip()
        );

        app.set_input_composing(Some((NIHON, None)));
        draw(&mut app);
        let input = app.hosted_input().expect(name);
        let row = &input.rows[0];
        assert_eq!(row.text(), format!("hi{NIHON}"), "{name}");
        assert_eq!(row.composing, Some(2..2 + NIHON.len()), "{name}");
        assert_eq!(input.caret, Some((0, 2 + NIHON.len())), "{name}");
        assert_eq!(app.input(), "hi", "{name}: nothing typed");
    }
}

#[test]
fn with_the_switch_off_every_state_draws_its_input_in_the_grid() {
    for (name, state) in states() {
        let mut app = state();
        typed(&mut app, "hi");
        let screen = text_of(&draw(&mut app));
        assert!(app.hosted_input().is_none(), "{name}");
        assert!(app.input_clip().is_empty(), "{name}");
        assert!(screen.contains("hi"), "{name}\n{screen}");
    }
}

#[test]
fn an_empty_chats_waiting_thumbnail_is_left_to_the_front_end() {
    let mut app = empty_chat();
    app.set_host_chat(true);
    let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 10, 10, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).unwrap();
    app.attach_image(png.get_ref()).unwrap();
    draw(&mut app);
    assert!(app.chat_view().is_none());
    let thumbs = app.pending_thumbs();
    assert!(!thumbs.is_empty(), "the strip shows its thumbnail");
    for thumb in thumbs {
        assert!(
            covered(app.input_clip(), thumb.cells),
            "{:?} not in {:?}",
            thumb.cells,
            app.input_clip()
        );
    }
}
