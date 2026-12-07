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
