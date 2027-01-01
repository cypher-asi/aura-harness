//! Resolve the remote receiver's model before checking its plan or
//! constructing its request.
//!
//! A cloud turn always names its model: a node has no default model of
//! its own for chat runs, so a turn sent without one fails on the
//! machine with "model name must not be empty". Placement and turns
//! resolve Gate the same way and never reroute a pinned plan.
use super::*;
use crate::model_selection::ModelSelection;
use aura_core_auth::{Owner, ProviderKind};

/// Only a Gateway turn receives a token. Managed failures must never fall
/// through to the desktop ZID session or the plan-limit fallback.
pub(super) async fn authorize(
    state: &LoopState<'_>,
    hub: &CloudHub,
    agent: AgentId,
    ask: &mut TurnAsk,
) -> Result<(), String> {
    if hub.managed_fleet() {
        let model = ask.model.as_deref().unwrap_or_default();
        let (grant, revision) = hub
            .managed_model_token(agent, model)
            .await
            .map_err(|error| error.to_string())?;
        ask.managed_revision = Some(revision);
        ask.auth_jwt = grant.map(|token| token.expose().to_owned());
        ask.plan_limit_fallback = Some(aura_model::PlanLimitFallback::Off.as_str().to_owned());
    } else {
        ask.auth_jwt = legacy_model_token(state, agent).await;
    }
    Ok(())
}

fn receiver_models(state: &LoopState<'_>, agent: AgentId) -> ModelSelection {
    let choice = state.model_choice(agent);
    state.models.for_choice(choice.as_deref())
}

/// A launch grant delegates Gateway requests, not desktop subscriptions.
/// Preserve plan refusals: never silently turn a subscription into billed use.
pub(super) fn linked_plans(state: &LoopState<'_>, owner: &Owner) -> Vec<ProviderKind> {
    if state.hub.is_cloud_hub() {
        return Vec::new();
    }
    state.auth.linked_plans(owner)
}

/// Only managed machines need a model at placement. An empty id makes
/// preparation fail; `None` would allow a machine without a selected route.
pub(in crate::event_loop::cloud) fn placement(
    state: &LoopState<'_>,
    hub: &CloudHub,
    agent: AgentId,
    owner: &Owner,
) -> Option<String> {
    hub.managed_fleet().then(|| {
        let linked = linked_plans(state, owner);
        machine_model(&receiver_models(state, agent), &linked, true).unwrap_or_default()
    })
}

pub(in crate::event_loop) fn request(
    state: &LoopState<'_>,
    agent: AgentId,
    linked: &[ProviderKind],
) -> Result<TurnAsk, String> {
    let managed = state.cloud.hub().is_some_and(|hub| hub.managed_fleet());
    let model = machine_model(&receiver_models(state, agent), linked, managed)?;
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
    linked: &[ProviderKind],
    managed: bool,
) -> Result<String, String> {
    if models.is_gate() {
        return gate_machine_pick(models, linked, managed);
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

/// Managed Gate may pick a linked subscription, but choosing Gate
/// does not authorize a metered turn when those plans are unavailable.
fn gate_machine_pick(
    models: &ModelSelection,
    linked: &[ProviderKind],
    managed: bool,
) -> Result<String, String> {
    let mut runnable = models.gate_candidates();
    runnable.retain(|candidate| runs_on_machine(&candidate.id, linked));
    if managed {
        runnable.retain(|candidate| {
            matches!(
                plan_of_model(&candidate.id),
                Some(ProviderKind::Claude | ProviderKind::Chatgpt | ProviderKind::Grok)
            )
        });
        if runnable.is_empty() {
            return Err(
                "Gate needs an available plan on this managed machine. Link one with \
                 `/login claude`, `/login chatgpt` or `/login grok`, or explicitly choose a Gateway model \
                 with `/model`."
                    .into(),
            );
        }
    }
    aura_gate::route::fixed_pick(&runnable)
        .map(|pick| pick.id.clone())
        .ok_or_else(|| {
            "Gate has no model this cloud agent's machine can run. Link a plan \
             (`/login claude`, `/login chatgpt`, `/login grok`), sign in with `/login`, or choose a cloud \
             model for it."
                .to_string()
        })
}

/// Whether `model` can run on a cloud machine: not Gate or a model on
/// this computer, and a plan model only when its plan is `linked`.
pub(in crate::event_loop::cloud) fn runs_on_machine(model: &str, linked: &[ProviderKind]) -> bool {
    !model.trim().is_empty()
        && model != aura_model::model_catalog::GATE_MODEL_ID
        && !model.starts_with("local/")
        && plan_of_model(model).is_none_or(|kind| linked.contains(&kind))
}

/// A pinned plan model must run on that plan, never a paid substitute.
fn plan_refusal(model: &str, linked: &[ProviderKind]) -> Option<String> {
    let kind = plan_of_model(model)?;
    (!linked.contains(&kind)).then(|| {
        format!(
            "Sign in to {} (`/login {}`) to use it from cloud agents.",
            kind.label(),
            kind.id()
        )
    })
}

/// The plan a model id is served by (`claude/...`, `chatgpt/...`, `grok/...`,
/// `openrouter/...`), if any.
pub(in crate::event_loop::cloud) fn plan_of_model(model: &str) -> Option<ProviderKind> {
    let (prefix, _) = model.split_once('/')?;
    prefix
        .parse::<ProviderKind>()
        .ok()
        .filter(|kind| aura_engine_cloud::plans::plan_host(*kind).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_model::model_catalog::GATE_MODEL_ID;

    fn with_gateway(model: &str, plans: &[ProviderKind]) -> ModelSelection {
        ModelSelection::signed_in(
            &aura_agent::AgentLoopConfig::for_agent("test"),
            model,
            aura_auth::AuthSummary {
                zid_user: Some("fixture".into()),
                subscriptions: plans.to_vec(),
                ..Default::default()
            },
        )
    }

    #[test]
    fn managed_gate_prefers_each_linked_plan_and_direct_gate_keeps_its_pick() {
        for plan in [
            ProviderKind::Chatgpt,
            ProviderKind::Claude,
            ProviderKind::Grok,
        ] {
            let models =
                with_gateway("aura-claude-opus-4-7", &[plan]).for_choice(Some(GATE_MODEL_ID));
            let selected = machine_model(&models, &[plan], true).unwrap();
            assert_eq!(plan_of_model(&selected), Some(plan));
            let direct = machine_model(&models, &[plan], false).unwrap();
            assert_eq!(direct, models.route().unwrap().id);
        }
    }

    #[test]
    fn only_an_explicit_managed_gateway_pick_can_spend_without_a_plan() {
        let gateway = "aura-claude-opus-4-7";
        let models = with_gateway(gateway, &[]);
        assert_eq!(machine_model(&models, &[], true).unwrap(), gateway);
        let gate = models.for_choice(Some(GATE_MODEL_ID));
        let why = machine_model(&gate, &[], true).unwrap_err();
        assert!(why.contains("/login") && why.contains("/model"), "{why}");
        assert_eq!(
            machine_model(&gate, &[], false).unwrap(),
            gate.route().unwrap().id
        );
        // A stale catalog can still list a plan that was just unlinked.
        let stale = with_gateway(GATE_MODEL_ID, &[ProviderKind::Claude]);
        assert!(machine_model(&stale, &[], true).is_err());
    }

    #[test]
    fn managed_pins_keep_their_route_or_refuse_an_unlinked_plan() {
        let linked = [ProviderKind::Claude];
        for id in ["aura-claude-opus-4-7", "claude/claude-opus-4-7"] {
            let models = with_gateway(id, &linked);
            assert_eq!(machine_model(&models, &linked, true).unwrap(), id);
        }
        let models = with_gateway("chatgpt/gpt-6.3-astra", &linked);
        let why = machine_model(&models, &linked, true).unwrap_err();
        assert!(why.contains("/login chatgpt"), "{why}");
    }
}
