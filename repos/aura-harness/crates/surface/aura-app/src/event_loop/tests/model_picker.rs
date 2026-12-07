//! The agent-facing picker works on the caller without taking focus from the user.

use super::*;
use aura_core_auth::ProviderKind;

const CLAUDE: &str = "claude/claude-sonnet-4-6";
const OPUS: &str = "claude/claude-opus-4-7";
const ASTRA: &str = "chatgpt/gpt-6.2-astra";

fn sign_in(state: &mut LoopState<'_>) {
    state.models = ModelSelection::signed_in(
        state.agent_loop.config(),
        CLAUDE,
        aura_auth::AuthSummary {
            subscriptions: vec![ProviderKind::Claude],
            ..Default::default()
        },
    );
}

#[tokio::test]
async fn listing_reflects_the_callers_inherited_choice_and_plan_availability() {
    let (f, _commands) = fixture();
    let coordinator = inbox::channel_with_member(&f).await;
    let mut b = borrowed(&f);
    let mut state = loop_state(&f, &mut b);
    sign_in(&mut state);
    state.model_picker(coordinator, Some(OPUS)).await.unwrap();

    let list = state.model_picker(f.second, None).await.unwrap();
    assert_eq!(list["current"], OPUS);
    assert_eq!(list["turn_model"], OPUS);
    assert_eq!(list["scope"], "inherited channel coordinator selection");
    let options = list["options"].as_array().unwrap();
    for (id, available) in [(OPUS, true), (ASTRA, false)] {
        let row = options.iter().find(|row| row["id"] == id).expect(id);
        assert_eq!(row["available"], available, "{id}");
    }
    assert_eq!(state.models.pick(f.second), None, "listing must not pin");
    assert_eq!(state.models.current(), CLAUDE);
}

#[tokio::test]
async fn changing_a_background_chat_leaves_the_focused_explicit_pick_alone() {
    let (f, _commands) = fixture();
    let mut b = borrowed(&f);
    let mut state = loop_state(&f, &mut b);
    sign_in(&mut state);
    state.models.select_for(f.first, OPUS).unwrap();

    state.model_picker(f.second, Some(CLAUDE)).await.unwrap();

    assert_eq!(state.active, f.first);
    assert_eq!(state.model_choice(f.second).as_deref(), Some(CLAUDE));
    assert_eq!(state.model_choice(f.first).as_deref(), Some(OPUS));
    let UiCommand::SetModels { current, .. } = state.models.ui_command() else {
        panic!("expected the focused picker's models");
    };
    assert_eq!(current, OPUS);
}

#[tokio::test]
async fn rejected_choices_preserve_the_callers_previous_pick() {
    let (f, _commands) = fixture();
    let mut b = borrowed(&f);
    let mut state = loop_state(&f, &mut b);
    sign_in(&mut state);
    state.model_picker(f.second, Some(OPUS)).await.unwrap();

    for id in [ASTRA, "claude/not-a-listed-model"] {
        state.model_picker(f.second, Some(id)).await.unwrap_err();
        assert_eq!(state.model_choice(f.second).as_deref(), Some(OPUS));
        assert_eq!(state.models.current(), CLAUDE);
    }
}
