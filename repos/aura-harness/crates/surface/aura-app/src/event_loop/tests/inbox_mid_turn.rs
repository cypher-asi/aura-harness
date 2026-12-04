//! An inbox message queued for a busy agent waits in the agent's queue:
//! it never goes into the running turn, and it starts the next turn
//! instead. A message on a new subject is queued by default; the sender
//! can queue a follow-up too ([`DeliveryMode::Queue`]). See
//! `follow_ups.rs` for the messages that go into a running turn or stop
//! it.

use super::inbox::{assign_footer_asking, channel_with_member, code, SLOW_FOOTER};
use super::*;
use crate::event_loop::inbox::{HubLink, PeerHooks};
use aura_exec_tools::{AgentControlHook, AgentMessage, DeliveryMode};

const RE_REVIEW: &str = "Re-review: two fixes on the footer.";

#[tokio::test]
async fn an_inbox_message_queued_mid_turn_waits_for_the_turn_to_end() {
    waits_for_the_turn_to_end(None, Some(DeliveryMode::Queue)).await;
}

#[tokio::test]
async fn a_message_on_a_new_subject_mid_turn_is_queued_by_default() {
    waits_for_the_turn_to_end(Some("Release notes"), None).await;
}

/// The coordinator writes [`RE_REVIEW`] about `subject`, delivered as
/// `delivery`, to a member busy on its assignment: the message waits.
async fn waits_for_the_turn_to_end(subject: Option<&str>, delivery: Option<DeliveryMode>) {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let worker = code(&fixture, member);
    assign_footer_asking(&fixture, coordinator, &worker, SLOW_FOOTER).await;
    notices::handle_notice(&mut state, notices.try_recv().unwrap()).await;
    assert!(state.hub.is_running(member), "the assignment is under way");

    // The coordinator writes to it while it works.
    write(&fixture, coordinator, &worker, subject, delivery).await;
    let request = notices.try_recv().unwrap();
    notices::handle_notice(&mut state, request).await;
    assert!(
        state.hub.is_running(member),
        "its turn runs on, not stopped"
    );
    assert_eq!(
        state.queued.len(member),
        1,
        "the message waits in its queue"
    );

    // Its turn ends as it would have, without the message in it.
    fixture.gate.add_permits(2);
    let first = next_done(&mut done).await;
    assert_eq!(first.failure, None);
    let first_texts = texts_of(&first);
    assert!(
        !first_texts.iter().any(|text| text.contains(RE_REVIEW)),
        "{first_texts:?}"
    );
    assert!(first.unseen.is_empty());
    handle_work_done(&mut state, first).await;

    // Then the message starts the next turn.
    assert!(state.hub.is_running(member));
    assert_eq!(state.queued.len(member), 0);
    let second = next_done(&mut done).await;
    handle_work_done(&mut state, second).await;
    let asked = user_texts(&state, member);
    assert!(
        asked.last().is_some_and(|text| text.contains(RE_REVIEW)),
        "{asked:?}"
    );
}

/// `RE_REVIEW` from `from` to `to`, about `subject`, delivered as
/// `delivery`, sent as its `send_to_agent` sends it.
async fn write(
    fixture: &Fixture,
    from: AgentId,
    to: &str,
    subject: Option<&str>,
    delivery: Option<DeliveryMode>,
) {
    let link = HubLink::default();
    link.set(&fixture.hub);
    let message = AgentMessage {
        delivery,
        ..AgentMessage::new(to, RE_REVIEW)
    };
    PeerHooks::new(link, from, None)
        .deliver_message_in_thread(message, subject)
        .await
        .unwrap();
}

/// The text of each message of the conversation `done` left.
pub(super) fn texts_of(done: &WorkDone) -> Vec<String> {
    done.session.as_ref().map_or_else(Vec::new, |session| {
        session
            .messages
            .iter()
            .map(aura_model::Message::text_content)
            .collect()
    })
}
