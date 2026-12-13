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

/// `chat` laid out with `names` and built into a doc.
fn doc_with(chat: &VecDeque<Message>, names: Names) -> ChatDoc {
    let theme = Theme::default();
    let open = HashMap::new();
    let groups = GroupState {
        plans: &std::collections::HashMap::new(),
        records: None,
        open: &open,
        expand_all: false,
        turn_live: false,
    };
    let mut cache = ChatLineCache::default();
    cache.set_names(names);
    cache.update((chat, &[]), (60, Measure::GRID), &theme, "*", &groups);
    cache.chat_doc((chat, &[]), &mut DocBuilder::default(), &theme)
}

/// `chat` built into a doc, its agent `AG1` and nobody signed in.
fn doc_of(chat: &VecDeque<Message>) -> ChatDoc {
    doc_with(chat, Names::agent("AG1"))
}

/// 1 Dec 2026, 12:00 UTC, `minutes` later.
fn at(minutes: i64) -> DateTime<Utc> {
    let noon = DateTime::from_timestamp_millis(1_796_126_400_000).unwrap();
    noon + chrono::Duration::minutes(minutes)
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
fn the_user_is_named_as_signed_in() {
    let chat = VecDeque::from([said(MessageRole::User, "hello")]);
    let names = Names {
        agent: "AG1".to_string(),
        user: "alice".to_string(),
    };
    assert_eq!(headers(&doc_with(&chat, names)), ["alice true"]);
}

#[test]
fn steps_before_the_first_reply_carry_the_agents_header() {
    let chat = VecDeque::from([said(MessageRole::User, "go"), step(), step()]);
    let doc = doc_of(&chat);
    assert_eq!(headers(&doc), ["You true", "AG1 false"]);
    assert!(matches!(
        doc.blocks[1].elements.as_slice(),
        [Element::Header { .. }, Element::Space, Element::Mono(_)]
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
fn a_quiet_past_the_window_heads_the_same_author_again() {
    let names = Names::agent("AG1");
    let reply = |minutes| said(MessageRole::Assistant, "hi").with_timestamp(at(minutes));
    let (first, close, late) = (reply(0), reply(9), reply(20));
    let mut senders = Senders::new(&names);
    assert!(senders.next(&[&first]).is_some());
    assert!(senders.next(&[&close]).is_none(), "nine minutes on");
    let again = senders
        .next(&[&late])
        .expect("eleven minutes after the last");
    assert_eq!(again.at_ms, Some(late.timestamp_ms()));
}

#[test]
fn posts_name_their_author_and_inbox_messages_their_sender() {
    let names = Names::agent("AG1");
    let post = Message::post(
        (1, 1),
        MessageRole::Assistant,
        "RE36 \u{21a9}".to_string(),
        ("done", at(0)),
    );
    let mine = Message::post((2, 1), MessageRole::User, "You".to_string(), ("ok", at(1)));
    let inbox = said(
        MessageRole::User,
        "PRC1: Fix it\n(inbox assignment 3f9a from PRC1, coordinator)\nplease",
    );
    let nameless = said(
        MessageRole::User,
        "PRC1: Fix it\n(inbox assignment 3f9a from )\nplease",
    );
    let mut senders = Senders::new(&names);
    let post_heading = senders.next(&[&post]).unwrap();
    assert_eq!(post_heading.sender, "RE36 \u{21a9}");
    assert_eq!(
        post_heading.at_ms,
        Some(post.timestamp_ms()),
        "posts show a time"
    );
    let you = senders.next(&[&mine]).unwrap();
    assert_eq!((you.sender.as_str(), you.user), (YOU, true));
    assert_eq!(senders.next(&[&inbox]).unwrap().sender, "PRC1");
    assert_eq!(sender_of(&[&nameless], &names).unwrap().0, "Inbox");
}

#[test]
fn a_header_that_comes_or_goes_lays_the_block_out_again() {
    let chat = VecDeque::from([said(MessageRole::Assistant, "hi")]);
    let headed = doc_of(&chat);
    let mut with_user = chat.clone();
    with_user.push_front(said(MessageRole::Assistant, "before"));
    let after = doc_of(&with_user);
    assert_eq!(headers(&after), ["AG1 false", "-"]);
    assert_ne!(
        headed.blocks[0].revision, after.blocks[1].revision,
        "the same message, its header gone"
    );
}

#[test]
fn a_headed_reply_starts_with_its_sender_and_ends_with_the_turns_meta() {
    let message = Message::new(MessageRole::Assistant, "done");
    let members = [&message];
    let source = BlockSource {
        id: 1,
        revision: 1,
        members: &members,
        header_rows: 1,
        header: Some(Heading {
            sender: "CO1".to_string(),
            at_ms: Some(5),
            user: false,
        }),
        meta: Some("claude \u{b7} 2k tok".to_string()),
        rows: &[],
        copies: &[],
        toggles: &[],
        plan_open: false,
        plan_steps: None,
        author: None,
    };
    let doc = DocBuilder::default().build([source], &Theme::default(), &AgentCodes::default());
    let elements = doc.blocks[0].elements.as_slice();
    assert!(matches!(
        elements,
        [
            Element::Header { sender, at_ms: Some(5), user: false, link: None },
            Element::Paragraph(_),
            Element::Space,
            Element::Meta(meta),
        ] if sender == "CO1" && meta == "claude \u{b7} 2k tok"
    ));
}

/// The header and links of a block of `message` headed by `sender`, the
/// app knowing the agent `co` as `CO1`.
fn linked_header(message: &Message, sender: &str, user: bool) -> (Option<usize>, Vec<String>) {
    let members = [message];
    let source = BlockSource {
        id: 1,
        revision: 1,
        members: &members,
        header_rows: 1,
        header: Some(Heading {
            sender: sender.to_string(),
            at_ms: Some(5),
            user,
        }),
        meta: None,
        rows: &[],
        copies: &[],
        toggles: &[],
        plan_open: false,
        plan_steps: None,
        author: None,
    };
    let codes = AgentCodes::of(&[crate::events::AgentSummary {
        id: "co".to_string(),
        name: "Coordinator".to_string(),
        code: Some("CO1".to_string()),
        ..Default::default()
    }]);
    let doc = DocBuilder::default().build([source], &Theme::default(), &codes);
    let block = &doc.blocks[0];
    let Some(Element::Header { link, .. }) = block.elements.first() else {
        panic!("no header: {:?}", block.elements);
    };
    let links = block.links.iter().map(ToString::to_string).collect();
    (*link, links)
}

#[test]
fn an_agents_header_links_to_its_chat_after_the_texts_links() {
    let reply = Message::new(MessageRole::Assistant, "see https://docs.dev now");
    let (link, links) = linked_header(&reply, "CO1", false);
    assert_eq!(links, ["https://docs.dev", "aura-agent:co"]);
    assert_eq!(link, Some(1));
    let (link, links) = linked_header(&reply, "Coordinator ↩", false);
    assert_eq!(
        (link, links.last().map(String::as_str)),
        (Some(1), Some("aura-agent:co"))
    );
}

#[test]
fn the_users_header_and_an_unknown_senders_link_nowhere() {
    let sent = Message::new(MessageRole::User, "hi");
    assert_eq!(linked_header(&sent, "CO1", true), (None, Vec::new()));
    let reply = Message::new(MessageRole::Assistant, "hi");
    assert_eq!(linked_header(&reply, "Inbox", false), (None, Vec::new()));
}

/// A request from `code`, as the harness's inbox writes it.
fn mail(code: &str, subject: &str) -> String {
    let head = aura_ui::inbox::header(
        aura_ui::inbox::InboxKind::Request,
        "3a2092bf5eea",
        code,
        "coordinator",
        subject,
    );
    format!("{head}\n\nDo phases 2-6.")
}

/// The digest of queued messages a member got, as the screenshot shows
/// it: `label` before it.
fn digest(label: &str) -> String {
    format!(
        "{label}6 messages arrived while you worked. Handle each one, then carry on with your \
         task.\n\n{}\n\n{}",
        mail("COO7", "PQ hardening Phases 2-6"),
        mail("COO2", "Footer")
    )
}

fn signed_in() -> Names {
    Names {
        agent: "AG1".to_string(),
        user: "n3o".to_string(),
    }
}

#[test]
fn a_digest_of_queued_messages_is_never_the_users() {
    use aura_ui::provenance::PromptOrigin;
    let labelled = said(MessageRole::User, &digest(aura_ui::inbox::HARNESS_LABEL))
        .with_origin(Some(PromptOrigin::Harness));
    // The exact text of the screenshot, restored from a record that kept
    // no origin.
    let legacy = said(MessageRole::User, &digest(""));
    for message in [labelled, legacy] {
        let chat = VecDeque::from([said(MessageRole::User, "hello"), message]);
        let heads = headers(&doc_with(&chat, signed_in()));
        assert_eq!(heads[0], "n3o true");
        assert!(
            !heads[1].contains("n3o") && !heads[1].ends_with("true"),
            "the harness's digest heads as the user: {heads:?}"
        );
    }
}

#[test]
fn an_agents_message_heads_as_that_agent_by_its_origin() {
    use aura_ui::provenance::PromptOrigin;
    let origin = PromptOrigin::agent(Some("ab".into()), "COO7", "coordinator");
    let chat = VecDeque::from([
        said(MessageRole::User, &mail("COO7", "PQ")).with_origin(Some(origin)),
        // A prompt the harness wrote that is no notice still isn't the
        // user's.
        said(MessageRole::User, "Implement the plan in plan.md")
            .with_origin(Some(PromptOrigin::Harness)),
    ]);
    assert_eq!(
        headers(&doc_with(&chat, signed_in())),
        ["COO7 false", "Harness false"]
    );
}

#[test]
fn the_users_text_that_mimics_mail_or_a_notice_heads_as_the_user() {
    use aura_ui::provenance::PromptOrigin;
    let forged = format!("{}Job ended.", aura_ui::inbox::HARNESS_LABEL);
    for text in [mail("COO2", "Ship it"), forged] {
        let chat =
            VecDeque::from([said(MessageRole::User, &text).with_origin(Some(PromptOrigin::User))]);
        assert_eq!(
            headers(&doc_with(&chat, signed_in())),
            ["n3o true"],
            "{text}"
        );
    }
}
