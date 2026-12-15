//! A coordinator's messages from the harness and its members, gathered
//! into one turn ([`crate::event_loop::gather`]).

use super::inbox::channel_with_member;
use super::*;
use aura_ui::inbox::InboxKind;

/// A message for `to` saying `text`: from the harness, or from the inbox
/// as `inbox`, under the header its sender's inbox gives it.
pub(super) fn notice(to: AgentId, text: &str, inbox: Option<InboxKind>) -> notices::Notice {
    let prompt = match inbox {
        Some(kind) => {
            let header = aura_ui::inbox::header(kind, "1", "RUS1", "Member", text);
            format!("{header}\n\n{text}")
        }
        None => text.to_string(),
    };
    notices::Notice {
        to,
        shown: text.to_string(),
        prompt,
        inbox,
        topic: None,
        urgent: false,
    }
}

/// Finish the turn `agent` runs.
pub(super) async fn finish(
    state: &mut LoopState<'_>,
    done: &mut mpsc::Receiver<WorkDone>,
    agent: AgentId,
) {
    let finished = next_done(done).await;
    assert_eq!(finished.agent_id, agent);
    handle_work_done(state, finished).await;
}

#[tokio::test]
async fn an_idle_coordinators_notices_wait_for_each_other_and_start_one_turn() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let gathering = &fixture.hub.loop_work.gather;
    gathering.set_window(Duration::from_millis(50));
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    for text in ["Entry one merged.", "Entry two failed."] {
        notices::handle_notice(&mut state, notice(coordinator, text, None)).await;
    }
    assert!(!state.hub.is_running(coordinator), "the window is open");
    assert_eq!(state.queued.len(coordinator), 2);

    tokio::time::timeout(Duration::from_secs(5), gathering.due())
        .await
        .expect("the window ends");
    gather::start_due(&mut state).await;
    finish(&mut state, &mut done, coordinator).await;

    assert_eq!(state.queued.len(coordinator), 0);
    let texts = user_texts(&state, coordinator);
    assert_eq!(texts.len(), 1, "one turn: {texts:?}");
    assert!(texts[0].contains("Entry one merged.\n\n"), "{texts:?}");
    assert!(texts[0].ends_with("Entry two failed."), "{texts:?}");
}

#[tokio::test]
async fn a_busy_coordinators_replies_start_as_one_turn_after_its_own() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    handle_ui_event(&mut state, message(coordinator, "slow start", true), &links).await;
    for text in ["The footer is done.", "The header is done."] {
        let reply = notice(coordinator, text, Some(InboxKind::Reply));
        notices::handle_notice(&mut state, reply).await;
    }
    assert_eq!(state.queued.len(coordinator), 2);
    fixture.gate.add_permits(10);
    finish(&mut state, &mut done, coordinator).await;
    finish(&mut state, &mut done, coordinator).await;

    let texts = user_texts(&state, coordinator);
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert!(
        !texts[1].contains("messages arrived while you worked"),
        "a coordinator's fold has no header: {texts:?}"
    );
    assert!(texts[1].contains("The footer is done.\n\n"), "{texts:?}");
    assert!(texts[1].ends_with("The header is done."), "{texts:?}");
}

#[tokio::test]
async fn the_users_message_and_a_members_notice_never_wait() {
    let (fixture, _commands) = fixture();
    let coordinator = channel_with_member(&fixture).await;
    let member = fixture.second;
    fixture
        .hub
        .loop_work
        .gather
        .set_window(Duration::from_secs(60));
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    notices::handle_notice(&mut state, notice(member, "Your merge failed.", None)).await;
    assert_eq!(
        state.queued.len(member),
        0,
        "a member's notice starts at once"
    );
    finish(&mut state, &mut done, member).await;

    notices::handle_notice(&mut state, notice(coordinator, "Entry one merged.", None)).await;
    handle_ui_event(
        &mut state,
        message(coordinator, "What is left?", false),
        &links,
    )
    .await;
    assert!(
        state.hub.is_running(coordinator),
        "the user's message starts at once"
    );
    finish(&mut state, &mut done, coordinator).await;
    finish(&mut state, &mut done, coordinator).await;

    let texts = user_texts(&state, coordinator);
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert!(texts[0].contains("What is left?"), "{texts:?}");
    assert!(texts[1].ends_with("Entry one merged."), "{texts:?}");
}
