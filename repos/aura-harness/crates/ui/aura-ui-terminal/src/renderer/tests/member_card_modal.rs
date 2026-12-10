//! A click on a channel member's code in MEMBERS opens its card as a
//! dialog over the chat, drawn from the hover card's lines. Its name, the
//! title of its task, is no link: a click on it opens the member, as a
//! click anywhere else on the row does. Esc, a press off the box and its
//! close button close the dialog.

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

/// The app with `RUS433`'s card open from a click on its code, drawn once.
fn opened() -> (crate::App, Receiver<UiEvent>) {
    let (mut app, rx) = with_session();
    let code = cell_of(&mut app, "RUS433");
    click(&mut app, code);
    render_rows(&mut app, WIDTH);
    (app, rx)
}

/// The agents the app asked the session to put on screen, in order.
fn switches(rx: &mut Receiver<UiEvent>) -> Vec<String> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            UiEvent::FocusAgent(id) | UiEvent::SelectAgent(id) => Some(id),
            _ => None,
        })
        .collect()
}

/// Whether the app asked the session to put an agent on screen.
fn asked_to_switch(rx: &mut Receiver<UiEvent>) -> bool {
    !switches(rx).is_empty()
}

#[test]
fn the_pointer_on_a_members_name_is_no_link_and_on_its_code_is_one() {
    let mut app = app();
    let name = cell_of(&mut app, "Member hover card");
    let code = cell_of(&mut app, "RUS433");

    mouse_at(&mut app, MouseEventKind::Moved, (name.0 + 4, name.1));
    assert_eq!(app.hover(), Some(HoverTarget::ChannelMemberRow(1)));
    assert!(!app.hovers_link(), "the name shows no hand");
    let lit = render_buffer(&mut app, WIDTH);
    for x in name.0..name.0 + 13 {
        assert!(!underlined(&lit, (x, name.1)), "the name at column {x}");
    }

    mouse_at(&mut app, MouseEventKind::Moved, code);
    assert_eq!(app.hover(), Some(HoverTarget::ChannelMemberCode(1)));
    assert!(app.hovers_link(), "the code, which opens the card, does");
}

#[test]
fn a_click_on_a_members_code_opens_its_card_over_the_chat() {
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

/// The bug this guards: a member's first row is named by its task's
/// title, and a click on that title opened the card's modal instead of
/// the agent. It must do what a click on the rest of the row does.
#[test]
fn a_click_on_a_members_task_title_opens_it_as_its_row_does() {
    let mut first = app();
    let name = cell_of(&mut first, "Member hover card");
    let mut opened_by = |at: (u16, u16)| {
        let (mut app, mut rx) = with_session();
        render_rows(&mut app, WIDTH);
        click(&mut app, at);
        assert_eq!(app.dialog(), None, "no modal");
        let member = app.member_chat().map(|member| member.id.clone());
        (switches(&mut rx), member, app.selected_channel_member())
    };
    let by_title = opened_by((name.0 + 4, name.1));
    let by_row = opened_by((name.0, name.1 + 1));
    assert_eq!(by_title, by_row, "the same action as its row");
    assert_eq!(
        by_title.0,
        vec!["m1".to_string()],
        "the member is asked for"
    );
    assert_eq!(by_title.1.as_deref(), Some("m1"), "its chat shows");
}

#[test]
fn a_click_anywhere_else_on_the_row_opens_the_member() {
    let mut first = app();
    let name = cell_of(&mut first, "Member hover card");
    for (what, at) in [
        ("its second row", (name.0, name.1 + 1)),
        ("its name", name),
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
fn a_subagents_code_opens_its_card_and_its_name_opens_it() {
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
    let name = cell_of(&mut app, "explorer");
    let code = cell_of(&mut app, "EXP1");
    mouse_at(&mut app, MouseEventKind::Moved, name);
    assert_eq!(app.hover(), Some(HoverTarget::ChannelMemberRow(3)));
    mouse_at(&mut app, MouseEventKind::Moved, code);
    assert_eq!(app.hover(), Some(HoverTarget::ChannelMemberCode(3)));
    click(&mut app, code);
    assert_eq!(app.dialog(), Some(Dialog::MemberCard));
    let screen = render_rows(&mut app, WIDTH).join("\n");
    assert!(screen.contains("EXP1 explorer"), "{screen}");
}
