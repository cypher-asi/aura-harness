//! A cloud turn's model calls counted as they end: each call's usage the
//! node sends ([`RemoteEvent::ModelCall`]) is priced here as a local
//! agent's calls are and added to the agent's totals in its chat and on
//! its card ([`UiCommand::CallStats`]). The copy of the session at the
//! turn's end sets the totals exactly again.

use super::forward::TurnExtras;
use super::*;
use crate::event_loop::hud::call_stats;
use aura_agent::ModelCallNotice;
use aura_gate::compare::ModelCall;
use aura_model::Usage;

/// Count `event` in the agent's totals when it is a model call's usage;
/// returns whether it was.
pub(super) async fn counts_model_call(
    ui: &AgentUi,
    extras: &TurnExtras,
    event: &RemoteEvent,
) -> bool {
    let RemoteEvent::ModelCall(notice) = event else {
        return false;
    };
    let call = model_call(notice);
    ui.send(UiCommand::CallStats(call_stats(
        &call,
        extras.context_limit,
    )))
    .await;
    true
}

/// The call `notice` tells of, as the app prices a call.
pub(super) fn model_call(notice: &ModelCallNotice) -> ModelCall {
    ModelCall {
        cost: Default::default(),
        model: notice.model.clone(),
        route: notice.route.clone(),
        purpose: None,
        usage: Usage {
            input_tokens: notice.input_tokens,
            output_tokens: notice.output_tokens,
            cache_creation_input_tokens: notice.cache_creation_input_tokens,
            cache_read_input_tokens: notice.cache_read_input_tokens,
        },
    }
}
