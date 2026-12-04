use super::*;
use crate::app::agent_links::AgentCodes;
use crate::components::Activity;
use crate::renderer::chat_lines::doc::{BlockSource, DocBuilder};
use crate::renderer::chat_lines::{ChatLineCache, GroupState};
use crate::renderer::text::Measure;
use crate::view::chat::{ChatDoc, Element};
use crate::Theme;
use chrono::{DateTime, Utc};
use std::collections::{HashMap, VecDeque};

/// Each block's header as `sender user`, or `-` for none.
fn headers(doc: &ChatDoc) -> Vec<String> {
    (doc.blocks.iter())
        .map(|block| match block.elements.first() {
            Some(Element::Header { sender, user, .. }) => format!("{sender} {user}"),
            _ => "-".to_string(),
        })
        .collect()
}

/// `chat` laid out and built into a doc, its agent `AG1`.
fn doc_of(chat: &VecDeque<Message>) -> ChatDoc {
    let theme = Theme::default();
    let open = HashMap::new();
    let groups = GroupState {
        open: &open,
        expand_all: false,
        turn_live: false,
    };
    let mut cache = ChatLineCache::default();
    cache.update((chat, &[]), (60, Measure::GRID), &theme, "*", &groups);
    cache.chat_doc((chat, &[]), (&mut DocBuilder::default(), "AG1"), &theme)
}

fn step() -> Message {
    let mut step = Message::activity(Activity::tool("c1", "read_file", "{}"), false);
    step.update_activity(|activity| activity.finish("read"));
    step
}

fn said(role: MessageRole, text: &str) -> Message {
    Message::new(role, text)
}

#[test]
fn a_turn_reads_as_one_group_of_the_user_then_one_of_the_agent() {
    let chat = VecDeque::from([
        said(MessageRole::User, "hello"),
        step(),
        said(MessageRole::Assistant, "found it"),
        step(),
        said(MessageRole::Assistant, "and fixed it"),
        said(MessageRole::User, "thanks"),
    ]);
    assert_eq!(
        headers(&doc_of(&chat)),
        ["You true", "AG1 false", "-", "-", "-", "You true"]
    );
}

#[test]
fn steps_before_the_first_reply_carry_the_agents_header() {
    let chat = VecDeque::from([said(MessageRole::User, "go"), step(), step()]);
    let doc = doc_of(&chat);
    assert_eq!(headers(&doc), ["You true", "AG1 false"]);
    assert!(matches!(
        doc.blocks[1].elements.as_slice(),
        [Element::Header { .. }, Element::Mono(_)]
    ));
}

#[test]
fn a_notice_neither_heads_nor_breaks_a_group() {
    let notice = || said(MessageRole::System, "policy: read_file allowed");
    let chat = VecDeque::from([
        said(MessageRole::User, "go"),
        notice(),
        said(MessageRole::Assistant, "on it"),
        notice(),
        said(MessageRole::Assistant, "done"),
    ]);
    assert_eq!(
        headers(&doc_of(&chat)),
        ["You true", "-", "AG1 false", "-", "-"]
    );
}

#[test]
fn posts_name_their_author_and_inbox_messages_their_sender() {
    let at: DateTime<Utc> = DateTime::from_timestamp_millis(1_700_000_000_000).unwrap();
    let post = Message::post(
        (1, 1),
        MessageRole::Assistant,
        "RE36 \u{21a9}".to_string(),
        ("done", at),
    );
    let mine = Message::post((2, 1), MessageRole::User, "You".to_string(), ("ok", at));
    let inbox = said(
        MessageRole::User,
        "PRC1: Fix it\n(inbox assignment 3f9a from PRC1, coordinator)\nplease",
    );
    let nameless = said(
        MessageRole::User,
        "PRC1: Fix it\n(inbox assignment 3f9a from )\nplease",
    );
    let mut senders = Senders::new("AG1");
    let post_heading = senders.next(&[&post]).unwrap();
    assert_eq!(post_heading.sender, "RE36 \u{21a9}");
    assert_eq!(
        post_heading.at_ms,
        Some(1_700_000_000_000),
        "posts show a time"
    );
    let you = senders.next(&[&mine]).unwrap();
    assert_eq!((you.sender.as_str(), you.user), (YOU, true));
    assert_eq!(senders.next(&[&inbox]).unwrap().sender, "PRC1");
    assert_eq!(sender_of(&[&nameless], "AG1").unwrap().0, "Inbox");
}

#[test]
fn a_blocks_revision_moves_when_its_header_comes_or_goes() {
    let message = said(MessageRole::Assistant, "hi");
    let members = [&message];
    let source = |header: Option<Heading>| BlockSource {
        id: 1,
        revision: 7,
        members: &members,
        header,
        meta: None,
        rows: &[],
        copies: &[],
    };
    let heading = || {
        Some(Heading {
            sender: "AG1".to_string(),
            at_ms: Some(5),
            user: false,
        })
    };
    let mut builder = DocBuilder::default();
    let mut revision = |header| {
        let doc = builder.build([source(header)], &Theme::default(), &AgentCodes::default());
        doc.blocks[0].revision
    };
    let bare = revision(None);
    let headed = revision(heading());
    assert_ne!(bare, headed);
    assert_eq!(
        revision(heading()),
        headed,
        "the same header, the same block"
    );
    assert_eq!(revision(None), bare);
}

#[test]
fn a_headed_reply_starts_with_its_sender_and_ends_with_the_turns_meta() {
    let message = Message::new(MessageRole::Assistant, "done");
    let members = [&message];
    let source = BlockSource {
        id: 1,
        revision: 1,
        members: &members,
        header: Some(Heading {
            sender: "CO1".to_string(),
            at_ms: Some(5),
            user: false,
        }),
        meta: Some("claude \u{b7} 2k tok".to_string()),
        rows: &[],
        copies: &[],
    };
    let doc = DocBuilder::default().build([source], &Theme::default(), &AgentCodes::default());
    let elements = doc.blocks[0].elements.as_slice();
    assert!(matches!(
        elements,
        [
            Element::Header { sender, at_ms: Some(5), user: false },
            Element::Paragraph(_),
            Element::Meta(meta),
        ] if sender == "CO1" && meta == "claude \u{b7} 2k tok"
    ));
}
