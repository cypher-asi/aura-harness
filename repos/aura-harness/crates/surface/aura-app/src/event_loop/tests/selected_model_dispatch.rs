//! The picker changes future work, including a retry of an existing assignment.

use super::inbox::{assign_footer_asking, channel_with_member, code};
use super::*;
use crate::event_loop::model_tools::PickerAction;
use crate::event_loop::recover::{retry_now_for, Retrier};
use aura_core_auth::ProviderKind;

const CLAUDE: &str = "claude/claude-opus-4-7";
const ASTRA: &str = "chatgpt/gpt-6.2-astra";

const LIMITED_TASK: &str = "exercise the weekly limit fixing the footer";

pub(super) fn weekly_limit(
    request: &ModelRequest,
    auxiliary: bool,
    last: Option<&str>,
) -> Option<ReasonerError> {
    if auxiliary
        || request.model.as_str() != CLAUDE
        || !last.is_some_and(|text| text.contains(LIMITED_TASK))
    {
        return None;
    }
    Some(ReasonerError::LimitReached(Box::new(
        aura_model::LimitReached {
            plan: Some(aura_model::Plan::Claude),
            status: 429,
            window: Some("7d".into()),
            resets_at: None,
            wait: Some(Duration::from_secs(3600)),
            message: "weekly quota".into(),
            request_id: None,
            extra_usage: None,
            account: None,
        },
    )))
}

/// The member has a definition default, not an explicit picker choice.
async fn member_on_claude(f: &Fixture) -> (AgentId, AgentId) {
    let coordinator = channel_with_member(f).await;
    std::fs::write(
        f._dirs[0].path().join("agent_defs/footer.md"),
        format!(
            "---\nname: footer\ndescription: Fixes links.\nmodel: {CLAUDE}\n---\nCheck links.\n"
        ),
    )
    .unwrap();
    assert!(f.hub.reload_definitions().is_empty());
    let member = subagents::lock(&f.hub.registry)
        .create_instance("footer", None)
        .unwrap();
    channels::join_parent_channel(&f.hub, coordinator, &member).unwrap();
    (coordinator, member.agent_id())
}

fn plans(state: &mut LoopState<'_>) {
    state.models = ModelSelection::signed_in(
        state.agent_loop.config(),
        CLAUDE,
        aura_auth::AuthSummary {
            subscriptions: vec![ProviderKind::Claude, ProviderKind::Chatgpt],
            ..Default::default()
        },
    );
}

fn calls(f: &Fixture, member: AgentId) -> Vec<Sent> {
    f.sent_by(member)
        .into_iter()
        .filter(|s| !s.auxiliary)
        .collect()
}

#[tokio::test]
async fn member_selection_reaches_the_next_local_send() {
    let (f, _commands) = fixture();
    let (_, member) = member_on_claude(&f).await;
    let mut b = borrowed(&f);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&f, &mut b);
    plans(&mut state);
    handle_ui_event(&mut state, UiEvent::SelectAgent(member.to_hex()), &links).await;
    handle_ui_event(&mut state, UiEvent::SelectModel(ASTRA.into()), &links).await;
    assert_eq!(state.models.current(), ASTRA);
    assert!(!state.hub.is_running(member));
    turn(&mut state, &mut done, &links, member, "inspect the footer").await;
    let sent = calls(&f, member);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].said.contains("inspect the footer"));
    assert_eq!(sent[0].model, ASTRA);
}

#[tokio::test]
async fn member_picker_reaches_the_next_local_send_with_another_chat_open() {
    let (f, _commands) = fixture();
    let (_, member) = member_on_claude(&f).await;
    let mut b = borrowed(&f);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&f, &mut b);
    plans(&mut state);
    assert_ne!(state.active, member);
    state
        .model_picker(member, &PickerAction::Select(ASTRA.into()))
        .await
        .unwrap();
    turn(&mut state, &mut done, &links, member, "check links").await;
    let sent = calls(&f, member);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].model, ASTRA);
}

#[tokio::test]
async fn channel_selection_reaches_the_held_members_continuation() {
    held_member_continuation(false).await;
}

#[tokio::test]
async fn background_coordinator_picker_reaches_the_held_members_continuation() {
    held_member_continuation(true).await;
}

/// Pick [`ASTRA`] for `coordinator`: with its picker tool while another
/// chat is open, or as the user does, opening its chat first.
async fn pick_astra_for(
    state: &mut LoopState<'_>,
    coordinator: AgentId,
    links: &mpsc::Sender<auth::LinkOutcome>,
    background_picker: bool,
) {
    if background_picker {
        assert_ne!(state.active, coordinator);
        state
            .model_picker(coordinator, &PickerAction::Select(ASTRA.into()))
            .await
            .unwrap();
    } else {
        handle_ui_event(state, UiEvent::SelectAgent(coordinator.to_hex()), links).await;
        handle_ui_event(state, UiEvent::SelectModel(ASTRA.into()), links).await;
        assert_eq!(state.models.current(), ASTRA);
    }
}

async fn held_member_continuation(background_picker: bool) {
    let (f, _commands) = fixture();
    let (coordinator, member) = member_on_claude(&f).await;
    let mut notices = f.hub.take_notices();
    let mut b = borrowed(&f);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&f, &mut b);
    plans(&mut state);
    let task = LIMITED_TASK;
    assign_footer_asking(&f, coordinator, &code(&f, member), task).await;
    notices::handle_notice(&mut state, notices.try_recv().unwrap()).await;
    handle_work_done(&mut state, next_done(&mut done).await).await;
    let sent = calls(&f, member);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].model, CLAUDE);
    assert!(state.hub.recovery.plan_wait(member).is_some());

    pick_astra_for(&mut state, coordinator, &links, background_picker).await;
    assert!(state.hub.recovery.plan_wait(member).is_some());
    assert_eq!(state.hub.inbox.owed_by(member), 1);
    assert!(!state.hub.is_running(member));
    assert_eq!(calls(&f, member).len(), 1);

    assert!(retry_now_for(&mut state, member, Retrier::User).await);
    assert!(!retry_now_for(&mut state, member, Retrier::User).await);
    let finished = next_done(&mut done).await;
    assert_eq!(finished.agent_id, member);
    handle_work_done(&mut state, finished).await;
    let sent = calls(&f, member);
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert!(sent[1].history.iter().any(|text| text.contains(task)));
    assert!(sent[1].said.contains("Footer"), "{}", sent[1].said);
    assert_eq!(sent[1].model, ASTRA);
    assert!(sent[1].system.contains(&format!(
        "Turn model: {ASTRA} (inherited channel coordinator selection)"
    )));
}

#[tokio::test]
async fn coordinator_selection_leaves_pinned_sibling_and_unrelated_chat_alone() {
    let (f, _commands) = fixture();
    let (coordinator, _) = member_on_claude(&f).await;
    let mut b = borrowed(&f);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&f, &mut b);
    plans(&mut state);
    state.models.select_for(f.second, CLAUDE).unwrap();
    state.models.select_for(coordinator, ASTRA).unwrap();
    for (receiver, model, scope) in [
        (coordinator, ASTRA, "explicit selection for this chat"),
        (f.second, CLAUDE, "explicit selection for this chat"),
        (f.first, CLAUDE, "application default"),
    ] {
        turn(
            &mut state,
            &mut done,
            &links,
            receiver,
            "inspect the footer",
        )
        .await;
        let sent = calls(&f, receiver);
        assert_eq!(sent.len(), 1, "{sent:?}");
        assert_eq!(sent[0].model, model);
        assert!(sent[0]
            .system
            .contains(&format!("Turn model: {model} ({scope})")));
    }
}

#[tokio::test]
async fn cloud_request_checks_the_receivers_plan_and_never_substitutes_a_paid_model() {
    let (f, _commands) = fixture();
    let (coordinator, member) = member_on_claude(&f).await;
    let mut b = borrowed(&f);
    let mut state = loop_state(&f, &mut b);
    plans(&mut state);
    state.models.select_for(f.second, CLAUDE).unwrap();
    state.models.select_for(coordinator, ASTRA).unwrap();
    let linked = [ProviderKind::Chatgpt, ProviderKind::Claude];
    for (receiver, expected) in [
        (coordinator, ASTRA),
        (member, ASTRA),
        (f.second, CLAUDE),
        (f.first, CLAUDE),
    ] {
        let ask = cloud::submit::model::request(&state, receiver, &linked).unwrap();
        assert_eq!(ask.model.as_deref(), Some(expected));
        assert!(ask
            .system_prompt
            .unwrap()
            .contains(&format!("Turn model: {expected}")));
    }
    assert!(cloud::submit::model::request(&state, member, &[ProviderKind::Claude]).is_err());
}
