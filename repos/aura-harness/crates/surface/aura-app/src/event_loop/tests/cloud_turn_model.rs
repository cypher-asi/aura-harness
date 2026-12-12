//! A cloud member's turn always names a real model: Gate is resolved to
//! a pick its machine can run, and a selection the machine can't run is
//! refused with why. A turn sent with no model failed on the node with
//! "model name must not be empty".

use super::*;
use aura_core_auth::ProviderKind;

const OPUS: &str = "claude/claude-opus-4-7";
const GATE: &str = aura_model::model_catalog::GATE_MODEL_ID;

fn on_gate(state: &mut LoopState<'_>, subscriptions: Vec<ProviderKind>) {
    state.models = ModelSelection::signed_in(
        state.agent_loop.config(),
        GATE,
        aura_auth::AuthSummary {
            subscriptions,
            ..Default::default()
        },
    );
}

fn assert_runs_on_the_machine(model: Option<&str>) {
    let model = model.expect("a cloud turn names its model");
    assert!(!model.trim().is_empty());
    assert_ne!(model, GATE);
    assert!(!model.starts_with("local/"), "{model}");
    assert!(model.starts_with("claude/"), "the linked plan's: {model}");
}

#[tokio::test]
async fn gate_by_default_sends_a_concrete_model_to_the_machine() {
    let (f, _commands) = fixture();
    let mut b = borrowed(&f);
    let mut state = loop_state(&f, &mut b);
    on_gate(&mut state, vec![ProviderKind::Claude]);
    assert_eq!(state.model_choice(f.first), None, "follows the default");

    let ask = cloud::submit::model::request(&state, f.first, &[ProviderKind::Claude]).unwrap();

    assert_runs_on_the_machine(ask.model.as_deref());
    let model = ask.model.unwrap();
    assert!(ask
        .system_prompt
        .unwrap()
        .contains(&format!("Turn model: {model} (application default)")));
}

#[tokio::test]
async fn a_members_own_gate_pick_beats_its_coordinators_and_still_names_a_model() {
    let (f, _commands) = fixture();
    let coordinator = inbox::channel_with_member(&f).await;
    let member = f.second;
    let mut b = borrowed(&f);
    let mut state = loop_state(&f, &mut b);
    on_gate(&mut state, vec![ProviderKind::Claude]);
    state.models.select_for(coordinator, OPUS).unwrap();
    state.models.select_for(member, GATE).unwrap();
    assert_eq!(state.model_choice(member).as_deref(), Some(GATE));

    let ask = cloud::submit::model::request(&state, member, &[ProviderKind::Claude]).unwrap();

    assert_runs_on_the_machine(ask.model.as_deref());
}

#[tokio::test]
async fn gate_with_nothing_the_machine_can_run_is_refused_with_what_to_do() {
    let (f, _commands) = fixture();
    let mut b = borrowed(&f);
    let mut state = loop_state(&f, &mut b);
    on_gate(&mut state, Vec::new());

    let why = cloud::submit::model::request(&state, f.first, &[]).unwrap_err();

    assert!(why.contains("/login"), "{why}");
    assert!(why.contains("choose a cloud model"), "{why}");
}

#[tokio::test]
async fn a_local_default_is_refused_rather_than_sent_without_a_model() {
    let (f, _commands) = fixture();
    let mut b = borrowed(&f);
    let mut state = loop_state(&f, &mut b);
    let local = aura_model::model_catalog::default_local_model_id();
    state.models = ModelSelection::fixed(state.agent_loop.config(), &local);
    assert_eq!(state.model_choice(f.first), None, "follows the default");

    let why = cloud::submit::model::request(&state, f.first, &[ProviderKind::Claude]).unwrap_err();

    assert!(why.contains(&local), "{why}");
    assert!(why.contains("Choose a cloud model"), "{why}");
}
