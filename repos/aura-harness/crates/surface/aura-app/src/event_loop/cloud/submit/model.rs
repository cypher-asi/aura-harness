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
