//! Resolve the remote receiver's model before checking its plan or
//! constructing its request.
//!
//! A cloud turn always names its model: a node has no default model of
//! its own for chat runs, so a turn sent without one fails on the
//! machine with "model name must not be empty". Gate is resolved here to
//! the pick a local turn starts from, among the models the machine can
//! run; a selection the machine can't run is refused with why.
use super::*;
use crate::model_selection::ModelSelection;

pub(in crate::event_loop) fn request(
    state: &LoopState<'_>,
    agent: AgentId,
    linked: &[aura_core_auth::ProviderKind],
) -> Result<TurnAsk, String> {
    let choice = state.model_choice(agent);
    let models = state.models.for_choice(choice.as_deref());
    let model = machine_model(&models, linked)?;
    let mut ask = state.hub.cloud_turn(agent);
    let note = format!("\n\n{}", state.dispatch_context(agent, &model));
    ask.system_prompt
        .get_or_insert_with(String::new)
        .push_str(&note);
    if let Some(skills) = &mut ask.skills {
        skills.full_system_prompt.push_str(&note);
    }
    ask.model = Some(model);
    Ok(ask)
}

/// The model a cloud turn under `models` runs on its machine, whose
/// owner has the plans `linked` here, or why it can't run there.
fn machine_model(
    models: &ModelSelection,
    linked: &[aura_core_auth::ProviderKind],
) -> Result<String, String> {
    if models.is_gate() {
        return gate_machine_pick(models, linked);
    }
    let current = models.current();
    if let Some(note) = plan_refusal(current, linked) {
        return Err(note);
    }
    if runs_on_machine(current, linked) {
        return Ok(current.to_owned());
    }
    let named = if current.trim().is_empty() {
        "an unnamed model"
    } else {
        current
    };
    Err(format!(
        "This cloud agent cannot run {named}. Choose a cloud model first."
    ))
}

/// Gate's default pick among the models a cloud machine can run: the one
/// a local turn starts from before its prompt is classified, leaving out
/// models on this computer and plans not linked here.
fn gate_machine_pick(
    models: &ModelSelection,
    linked: &[aura_core_auth::ProviderKind],
) -> Result<String, String> {
    let runnable: Vec<_> = (models.gate_candidates().into_iter())
        .filter(|candidate| runs_on_machine(&candidate.id, linked))
        .collect();
    aura_gate::route::fixed_pick(&runnable)
        .map(|pick| pick.id.clone())
        .ok_or_else(|| {
            "Gate has no model this cloud agent's machine can run. Link a plan \
             (`/login claude`, `/login chatgpt`), sign in with `/login`, or choose a cloud \
             model for it."
                .to_string()
        })
}

/// Whether `model` can run on a cloud machine: not Gate or a model on
/// this computer, and a plan model only when its plan is `linked`.
pub(in crate::event_loop::cloud) fn runs_on_machine(
    model: &str,
    linked: &[aura_core_auth::ProviderKind],
) -> bool {
    !model.trim().is_empty()
        && model != aura_model::model_catalog::GATE_MODEL_ID
        && !model.starts_with("local/")
        && plan_of_model(model).is_none_or(|kind| linked.contains(&kind))
}

/// Why `model` can't be used from cloud agents yet: a plan model runs on
/// the owner's plan, through the boxd secret their machine holds, so its
/// plan must be `linked` here.
fn plan_refusal(model: &str, linked: &[aura_core_auth::ProviderKind]) -> Option<String> {
    let kind = plan_of_model(model)?;
    (!linked.contains(&kind)).then(|| {
        format!(
            "Sign in to {} (`/login {}`) to use it from cloud agents.",
            kind.label(),
            kind.id()
        )
    })
}

/// The plan a model id is served by (`claude/...`, `chatgpt/...`,
/// `openrouter/...`), if any.
pub(in crate::event_loop::cloud) fn plan_of_model(
    model: &str,
) -> Option<aura_core_auth::ProviderKind> {
    let (prefix, _) = model.split_once('/')?;
    prefix
        .parse::<aura_core_auth::ProviderKind>()
        .ok()
        .filter(|kind| aura_engine_cloud::plans::plan_host(*kind).is_some())
}
