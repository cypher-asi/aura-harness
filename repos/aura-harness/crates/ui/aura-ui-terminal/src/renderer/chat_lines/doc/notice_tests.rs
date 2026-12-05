//! The harness's notices as the doc's notice lines (`docs/design-system.md`,
//! **Notice line**): each kind's label, facts as terminal text, long web
//! addresses short, a message of several lines one notice, and every
//! notice shown once.

use super::tests::{laid_out, notice_text};
use crate::components::{Message, MessageRole};
use crate::view::chat::{ChatDoc, Element, NoticeView};
use std::collections::VecDeque;

const LOGIN_URL: &str = "https://claude.ai/oauth/authorize?code=true&client_id=9d1c250a-e61b-44d9-88ed-5944d1962f5e&response_type=code&redirect_uri=https%3A%2F%2Fconsole.anthropic.com%2Foauth%2Fcode%2Fcallback&state=f0e1d2c3";

fn system(lines: &[&str]) -> VecDeque<Message> {
    (lines.iter())
        .map(|line| Message::new(MessageRole::System, line))
        .collect()
}

/// Every notice of `doc`, in order.
fn notices(doc: &ChatDoc) -> Vec<NoticeView> {
    (doc.blocks.iter())
        .flat_map(|block| block.elements.iter())
        .filter_map(|element| match element {
            Element::Notice(view) => Some(view.clone()),
            _ => None,
        })
        .collect()
}

/// The words of `view` set as terminal text.
fn facts(view: &NoticeView) -> Vec<String> {
    (view.lines.iter().flatten())
        .filter(|span| span.style.code)
        .map(|span| span.text.clone())
        .collect()
}

#[test]
fn each_kind_leads_with_its_label_and_sets_its_facts_apart() {
    let doc = laid_out(&system(&[
        "Merge queue: q1077 started testing: #575 RUS409 aura/x-rus409 on runner (waited 3 min)",
        "Local git: main fast-forwarded to 35407dd5 (2 commits from origin) in /home/n3o/code/aura.",
        "policy: read_file allowed by default",
    ]));
    let shown = notices(&doc);
    let texts: Vec<String> = shown.iter().map(notice_text).collect();
    assert_eq!(
        texts,
        [
            "Merge queue | q1077 started testing: #575 RUS409 aura/x-rus409 on runner (waited 3 min)",
            "Local git | main fast-forwarded to 35407dd5 (2 commits from origin) in /home/n3o/code/aura.",
            "policy: read_file allowed by default",
        ]
    );
    assert_eq!(
        facts(&shown[0]),
        ["q1077", "#575", "RUS409", "aura/x-rus409"]
    );
    assert_eq!(facts(&shown[1]), ["35407dd5", "/home/n3o/code/aura"]);
    assert!(facts(&shown[2]).is_empty());
    assert!(
        texts.iter().all(|text| !text.starts_with("* ")),
        "no `* ` lead: {texts:?}"
    );
}

#[test]
fn the_sign_in_notice_is_one_notice_with_its_long_url_short() {
    let text = format!(
        "Sign-in: Opened in your browser to sign in to Claude:\n{LOGIN_URL}\n\
         Waiting for the browser to finish (on another machine? use /login claude paste)."
    );
    let doc = laid_out(&system(&[text.as_str()]));
    let [notice] = notices(&doc).try_into().unwrap_or_else(|all: Vec<_>| {
        panic!("one notice: {all:?}");
    });
    assert_eq!(
        notice.label.as_ref().map(|label| label.text.as_str()),
        Some("Sign-in")
    );
    assert_eq!(notice.lines.len(), 3);
    let link = (notice.lines[1].iter())
        .find(|span| span.link.is_some())
        .expect("the URL is a link");
    assert_eq!(link.text, "claude.ai/oauth/authorize…");
    let block = &doc.blocks[0];
    assert_eq!(
        block
            .links
            .get(link.link.unwrap_or_default())
            .map(AsRef::as_ref),
        Some(LOGIN_URL),
        "the link goes to the whole address"
    );
}

#[test]
fn a_list_reads_as_one_notice_of_items() {
    let doc = laid_out(&system(&[
        "Members held until you act:\n- RUS1: the plan's limit\n- RUS2: signed out",
    ]));
    let texts: Vec<String> = notices(&doc).iter().map(notice_text).collect();
    assert_eq!(
        texts,
        ["Members held until you act: / • RUS1: the plan's limit / • RUS2: signed out"]
    );
}

#[test]
fn a_notice_the_turn_after_it_shows_again_is_shown_once() {
    let landed = "q1074 landed: #575 RUS409 aura/x-rus409 (merge 35407dd5)";
    let prompt = format!(
        "{}{}\n- {landed}\n<queue_landed branch=\"aura/x-rus409\" merge=\"35407dd5\"/>\n\n\
         Nothing here needs an answer.",
        aura_ui::inbox::HARNESS_LABEL,
        aura_ui::notice::QUEUE_CHANGES
    );
    let chat = VecDeque::from([
        Message::new(MessageRole::System, &format!("Merge queue: {landed}")),
        Message::new(MessageRole::User, &prompt),
    ]);
    let texts: Vec<String> = notices(&laid_out(&chat)).iter().map(notice_text).collect();
    assert_eq!(texts, [format!("Merge queue | {landed}")]);
}

#[test]
fn a_notice_repeated_right_after_itself_is_shown_once() {
    let line = "Merge queue: q1074 landed: #575 RUS409 aura/x (merge 35407dd5)";
    let doc = laid_out(&system(&[line, line, "Local git: main is back in sync"]));
    assert_eq!(notices(&doc).len(), 2);
}

#[test]
fn notices_that_differ_or_are_not_echoed_all_show() {
    let chat = VecDeque::from([
        Message::new(MessageRole::System, "Merge queue: q1 landed: RUS1 aura/a"),
        Message::new(MessageRole::System, "Merge queue: q2 landed: RUS2 aura/b"),
        Message::new(MessageRole::User, "What landed? q1 landed: RUS1 aura/a"),
    ]);
    assert_eq!(notices(&laid_out(&chat)).len(), 2);
}
