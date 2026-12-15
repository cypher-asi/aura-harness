//! A busy member's backlog: urgent messages first, folded into one turn
//! when its turn ends, with the merge queue's lines and stale notices
//! kept out ([`crate::event_loop::gather`], [`crate::event_loop::queue`]).

use super::gathered_messages::{finish, notice};
use super::inbox::channel_with_member;
use super::*;
use crate::event_loop::turns::{Prompt, Work};
use aura_ui::inbox::InboxKind;

#[tokio::test]
async fn a_busy_members_messages_start_as_one_turn_urgent_first() {
    let (fixture, _commands) = fixture();
    channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    handle_ui_event(&mut state, message(member, "slow job", true), &links).await;
    let reply = notice(member, "The footer is done.", Some(InboxKind::Reply));
    notices::handle_notice(&mut state, reply).await;
    let overlap = "Merge queue: q2 aura/a changes the same files as q3 aura/b (RUS3): src/y.rs.";
    let overlap = notices::Notice::line(member, overlap.to_string());
    notices::handle_notice(&mut state, overlap).await;
    let request = notices::Notice {
        urgent: true,
        ..notice(member, "Fix the header first.", Some(InboxKind::Request))
    };
    notices::handle_notice(&mut state, request).await;
    assert_eq!(state.queued.len(member), 2, "a line queues nothing");

    fixture.gate.add_permits(10);
    finish(&mut state, &mut done, member).await;
    finish(&mut state, &mut done, member).await;

    let texts = user_texts(&state, member);
    assert_eq!(texts.len(), 2, "one turn for the backlog: {texts:?}");
    let fold = &texts[1];
    assert!(
        fold.starts_with("Harness notice:\n2 messages arrived while you worked."),
        "{fold}"
    );
    let asked = fold.find("Fix the header first.").expect("the request");
    let replied = fold.find("The footer is done.").expect("the reply");
    assert!(asked < replied, "the urgent request first: {fold}");
    assert!(!fold.contains("Merge queue:"), "{fold}");

    // The record keeps who each prompt was from: the user's typed message
    // as the user's, the digest as the harness's, never the user's.
    let origins: Vec<_> = (fixture.hub.factory.store)
        .scan_record(member, 1, 10_000)
        .unwrap()
        .iter()
        .filter_map(|entry| entry.tx.prompt_payload())
        .map(|prompt| prompt.origin)
        .collect();
    assert_eq!(
        origins,
        [
            Some(aura_core_types::PromptOrigin::User),
            Some(aura_core_types::PromptOrigin::Harness)
        ]
    );
}

#[tokio::test]
async fn a_line_on_a_topic_drops_the_notices_waiting_on_it() {
    let (fixture, _commands) = fixture();
    let mut b = borrowed(&fixture);
    let first = fixture.first;
    let mut state = loop_state(&fixture, &mut b);
    let topic = "merge-queue:aura/x".to_string();
    let warning = Prompt {
        topic: Some(topic.clone()),
        urgent: true,
        ..Prompt::notice("Harness notice:\nYour merge would conflict.".to_string())
    };
    let other = Prompt::notice("Harness notice:\nA job finished.".to_string());
    for prompt in [warning, other] {
        state.queued.push_back(
            first,
            Work::Prompt {
                prompt,
                shown: false,
            },
        );
    }

    let landed = notices::Notice {
        topic: Some(topic),
        ..notices::Notice::line(first, "Merge queue: aura/x landed.".to_string())
    };
    notices::handle_notice(&mut state, landed).await;

    assert_eq!(state.queued.len(first), 1, "only what is over goes");
    let Some(Work::Prompt { prompt, .. }) = state.queued.front(first) else {
        panic!("the other notice waits");
    };
    assert!(prompt.text.ends_with("A job finished."), "{}", prompt.text);
}
