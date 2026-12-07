//! Resolve the remote receiver before checking its plan or constructing its request.
use super::*;

pub(in crate::event_loop) fn request(
    state: &LoopState<'_>,
    agent: AgentId,
    linked: &[aura_core_auth::ProviderKind],
) -> Result<TurnAsk, String> {
    let choice = state.model_choice(agent);
    let models = state.models.for_choice(choice.as_deref());
    let current = models.current();
    if choice.is_some() && current.starts_with("local/") {
        return Err(format!(
            "This cloud agent cannot run {current}. Choose a cloud model first."
        ));
    }
    if let Some(note) = plan_refusal(current, linked) {
        return Err(note);
    }
    let mut ask = state.hub.cloud_turn(agent);
    if runs_on_machine(current, linked) {
        ask.model = Some(current.to_owned());
        let note = format!("\n\n{}", state.dispatch_context(agent, current));
        ask.system_prompt
            .get_or_insert_with(String::new)
            .push_str(&note);
        if let Some(skills) = &mut ask.skills {
            skills.full_system_prompt.push_str(&note);
        }
    }
    Ok(ask)
}

/// Whether `model` can run on a cloud machine: not Gate or a model on
/// this computer, and a plan model only when its plan is `linked`.
pub(in crate::event_loop::cloud) fn runs_on_machine(
    model: &str,
    linked: &[aura_core_auth::ProviderKind],
) -> bool {
    !model.is_empty()
        && model != "gate"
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
