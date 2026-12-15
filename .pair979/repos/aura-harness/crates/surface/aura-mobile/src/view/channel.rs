//! One channel: its timeline, the reply being written, the approvals
//! waiting, and the composer.

use super::style::{
    ACTIONS, APPROVAL, AUTHOR, BODY, BUBBLE, CARD_PAD, COMPOSER, EMPTY, LINE, MINE, PAD, QUIET,
    TIMELINE,
};
use super::{button, header, input, paragraph, wrap, Room};
use crate::app::App;
use crate::keys::{self, Field};
use aura_ui_relay::{Approval, Author, Channel, Message};
use uuid::Uuid;
use zui::component::CrossAlign;
use zui::{Node, Point, ViewCx};

pub(super) fn channel(
    app: &App,
    (desktop, id): (Uuid, &str),
    cx: &ViewCx<'_>,
    room: &Room<'_>,
) -> Vec<Node> {
    let Some(channel) = app.channel(desktop, id) else {
        return vec![
            header(cx, true, "Channel", None),
            paragraph("This channel is no longer shared.", EMPTY, &BODY, room),
        ];
    };
    let stop = channel.busy.then(|| button(cx, keys::STOP, "Stop", false));
    vec![
        header(cx, true, &channel.title, stop),
        timeline(channel, cx, room),
        composer(app, cx),
    ]
}

/// The entries, oldest first, moved up so the newest show at the bottom.
fn timeline(channel: &Channel, cx: &ViewCx<'_>, room: &Room<'_>) -> Node {
    let width = (room.width - 2.0 * PAD - 2.0 * CARD_PAD).max(1.0);
    let mut entries: Vec<Node> = channel
        .messages
        .iter()
        .map(|message| entry(message, width, room))
        .collect();
    if !channel.streaming.trim().is_empty() {
        entries.push(bubble("Writing…", &channel.streaming, QUIET, width, room));
    }
    entries.extend(
        channel
            .approvals
            .iter()
            .map(|a| approval(a, width, cx, room)),
    );
    if entries.is_empty() {
        entries.push(paragraph("Nothing here yet.", EMPTY, &BODY, room));
    }
    let content = Node::column()
        .key(keys::TIMELINE_CONTENT)
        .class(TIMELINE)
        .children(entries)
        .offset(Point::new(0.0, -room.timeline_offset));
    Node::column()
        .key(keys::TIMELINE)
        .fill_height()
        .clip()
        .child(content)
}

fn entry(message: &Message, width: f32, room: &Room<'_>) -> Node {
    let (author, variant) = match &message.author {
        Author::User => ("You".to_string(), Some(MINE)),
        Author::Coordinator => ("Coordinator".to_string(), None),
        Author::Agent { name } => (name.clone(), None),
        Author::Tool { name } => return tool(name),
        Author::Harness => ("AURA".to_string(), Some(QUIET)),
    };
    bubble(&author, &message.text, variant.unwrap_or(""), width, room)
}

/// A tool call: one quiet line.
fn tool(name: &str) -> Node {
    Node::column()
        .class(BUBBLE)
        .variant(QUIET)
        .child(Node::text(format!("ran {name}")).class(AUTHOR))
}

/// A card with `author` over `text` broken into lines of `width`.
fn bubble(author: &str, text: &str, variant: &'static str, width: f32, room: &Room<'_>) -> Node {
    let lines = wrap::wrap(text, width, &BODY, room.measure);
    let mut node = Node::column()
        .class(BUBBLE)
        .child(Node::text(author.to_string()).class(AUTHOR))
        .children(lines.into_iter().map(|line| Node::text(line).class(LINE)));
    if !variant.is_empty() {
        node = node.variant(variant);
    }
    node
}

/// A tool call waiting for the user, with Allow and Deny.
fn approval(approval: &Approval, width: f32, cx: &ViewCx<'_>, room: &Room<'_>) -> Node {
    let words = format!("{}: {}", approval.tool, approval.description);
    let lines = wrap::wrap(&words, width, &BODY, room.measure);
    Node::column()
        .class(APPROVAL)
        .child(Node::text("Waiting for your approval").class(AUTHOR))
        .children(lines.into_iter().map(|line| Node::text(line).class(LINE)))
        .child(
            Node::row()
                .class(ACTIONS)
                .child(button(cx, &keys::allow(&approval.id), "Allow", true))
                .child(button(cx, &keys::deny(&approval.id), "Deny", false)),
        )
}

fn composer(app: &App, cx: &ViewCx<'_>) -> Node {
    Node::row()
        .class(COMPOSER)
        .align(CrossAlign::Center)
        .child(input(app, cx, Field::Composer, "Message").fill_width())
        .child(button(cx, keys::SEND, "Send", true))
}
