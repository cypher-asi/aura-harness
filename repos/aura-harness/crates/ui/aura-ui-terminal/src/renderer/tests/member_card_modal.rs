//! A click on a channel member's name in MEMBERS opens its card as a
//! dialog over the chat, drawn from the hover card's lines; the name is
//! underlined as a link under the pointer. A click anywhere else on the
//! row still opens the member. Esc, a press off the box and its close
//! button close the dialog.

use super::member_card::{app, cell_of, for_agent, zode};
use super::*;
use crate::app::{Dialog, HoverTarget};
use crate::events::{AgentSummary, QueuedItemView, UiCommand, UiEvent};
use crate::renderer::modals::MEMBER_CARD_GONE;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
use tokio::sync::mpsc::Receiver;

const WIDTH: u16 = 160;

fn click(app: &mut crate::App, at: (u16, u16)) {
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), at);
    mouse_at(app, MouseEventKind::Up(MouseButton::Left), at);
}

fn underlined(buffer: &ratatui::buffer::Buffer, (x, y): (u16, u16)) -> bool {
    buffer[(x, y)].modifier.contains(Modifier::UNDERLINED)
}

/// [`app`] with a session to ask for a switch, and the receiver that
/// keeps it open.
fn with_session() -> (crate::App, Receiver<UiEvent>) {
    let (tx, rx) = tokio::sync::mpsc::channel(64);
    (app().with_event_sender(tx), rx)
}

/// The app with `RUS433`'s card open from a click on its name, drawn once.
fn opened() -> (crate::App, Receiver<UiEvent>) {
    let (mut app, rx) = with_session();
    let name = cell_of(&mut app, "Member hover card");
    click(&mut app, name);
    render_rows(&mut app, WIDTH);
    (app, rx)
}

/// Whether the app asked the session to put an agent on screen.
fn asked_to_switch(rx: &mut Receiver<UiEvent>) -> bool {
    std::iter::from_fn(|| rx.try_recv().ok())
        .any(|event| matches!(event, UiEvent::FocusAgent(_) | UiEvent::SelectAgent(_)))
}

#[test]
fn the_pointer_on_a_members_name_underlines_it_as_a_link() {
    let mut app = app();
    let name = cell_of(&mut app, "Member hover card");
    let code = cell_of(&mut app, "RUS433");
    let rest = render_buffer(&mut app, WIDTH);
    assert!(!underlined(&rest, name), "plain at rest");

    mouse_at(&mut app, MouseEventKind::Moved, (name.0 + 4, name.1));
    assert_eq!(app.hover(), Some(HoverTarget::ChannelMemberName(1)));
    assert!(app.hovers_link(), "a front end shows the hand");
    let lit = render_buffer(&mut app, WIDTH);
    for x in name.0..name.0 + 13 {
        assert!(underlined(&lit, (x, name.1)), "the name at column {x}");
    }
    assert!(!underlined(&lit, code), "not the code");
    assert!(
        !underlined(&lit, (name.0, name.1 + 1)),
        "nor its second row"
    );
}

#[test]
fn a_click_on_a_members_name_opens_its_card_over_the_chat() {
    let (mut app, mut rx) = opened();
    assert_eq!(app.dialog(), Some(Dialog::MemberCard));
    assert_eq!(app.active_agent_id(), "co", "the member is not opened");
    assert!(!asked_to_switch(&mut rx), "nor asked for");
    assert!(app.member_chat().is_none());
    let screen = render_rows(&mut app, WIDTH).join("\n");
    for text in [
        "MEMBER",
        "RUS433 rust-engineer",
        "Member hover card",
        "Todos · 1 of 3 done",
        "◐ Draw the member card",
        "2 messages queued",
    ] {
        assert!(screen.contains(text), "no {text:?} in:\n{screen}");
    }
    let chat = app.areas.chat.expect("the chat panel");
    let frame = app.modal_area().expect("the dialog").frame;
    assert_eq!(frame.intersection(chat), frame, "inside the chat");
    // MEMBERS stays in view beside it.
    cell_of(&mut app, "REV1");
}

#[test]
fn esc_a_press_off_the_box_and_its_close_button_close_the_card() {
    let (mut app, _rx) = opened();
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.dialog(), None, "Esc");

    let (mut app, _rx) = opened();
    let other = cell_of(&mut app, "REV1");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), other);
    assert_eq!(app.dialog(), None, "a press off the box");
    assert!(app.member_chat().is_none(), "the press only closed it");

    let (mut app, _rx) = opened();
    let close = app.modal_area().and_then(|area| area.close).expect("close");
    mouse_at(
        &mut app,
        MouseEventKind::Down(MouseButton::Left),
        (close.x + 1, close.y),
    );
    assert_eq!(app.dialog(), None, "the close button");
    let screen = render_rows(&mut app, WIDTH).join("\n");
    assert!(!screen.contains("Todos · 1 of 3 done"), "{screen}");
}

#[test]
fn the_open_card_follows_its_members_queue() {
    let (mut app, _rx) = opened();
    let queued = |id| QueuedItemView {
        id,
        text: format!("message {id}"),
        editable: true,
        urgent: false,
    };
    app.process_command(for_agent(
        "m1",
        UiCommand::SetQueue(vec![queued(1), queued(2), queued(3)]),
    ));
    let screen = render_rows(&mut app, WIDTH).join("\n");
    assert!(screen.contains("3 messages queued"), "{screen}");
}

#[test]
fn the_card_says_so_once_its_member_left_the_channel() {
    let (mut app, _rx) = opened();
    let mut gone = zode(Vec::new());
    if let UiCommand::SetChannels(channels) = &mut gone {
        channels[0].members.retain(|member| member.id != "m1");
    }
    app.process_command(gone);
    let screen = render_rows(&mut app, WIDTH).join("\n");
    assert!(screen.contains(MEMBER_CARD_GONE), "{screen}");
}

#[test]
fn a_click_anywhere_else_on_the_row_opens_the_member() {
    let mut first = app();
    let name = cell_of(&mut first, "Member hover card");
    let code = cell_of(&mut first, "RUS433");
    for (what, at) in [
        ("its second row", (name.0, name.1 + 1)),
        ("its code", code),
        ("past its name", (name.0 + 19, name.1)),
        ("its icon", (name.0 - 2, name.1)),
    ] {
        let (mut app, mut rx) = with_session();
        render_rows(&mut app, WIDTH);
        click(&mut app, at);
        assert_eq!(app.dialog(), None, "{what}");
        assert_eq!(app.active_agent_id(), "m1", "{what}");
        assert!(asked_to_switch(&mut rx), "{what}");
    }
}

#[test]
fn a_subagents_name_is_a_link_at_its_indented_column() {
    let explorer = AgentSummary {
        id: "s1".into(),
        name: "explorer EXP1".into(),
        code: Some("EXP1".into()),
        definition: Some("explorer".into()),
        depth: 1,
        ..AgentSummary::default()
    };
    let mut app = app();
    app.process_command(zode(vec![explorer]));
    app.unfold_channel_members();
    let name = cell_of(&mut app, "explorer");
    mouse_at(&mut app, MouseEventKind::Moved, name);
    assert_eq!(app.hover(), Some(HoverTarget::ChannelMemberName(3)));
    mouse_at(&mut app, MouseEventKind::Moved, (name.0 - 2, name.1));
    assert_eq!(app.hover(), Some(HoverTarget::ChannelMemberRow(3)));
    click(&mut app, name);
    let screen = render_rows(&mut app, WIDTH).join("\n");
    assert!(screen.contains("EXP1 explorer"), "{screen}");
}
