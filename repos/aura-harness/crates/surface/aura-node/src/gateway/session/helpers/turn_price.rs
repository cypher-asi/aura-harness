//! What a node's turn cost at list prices, for the session totals its
//! checkpoint keeps and the app shows on the agent's card.
//!
//! The turn's tokens are summed over its calls; list prices are linear
//! in tokens, so pricing the sum at the session's model is pricing each
//! call. Calls a fallback served are priced at the session's model too.

use aura_agent::AgentLoopResult;
use aura_model::model_catalog::{
    backend_for, estimate_cost_usd, note_unpriced_model, ModelBackend,
};
use aura_model::Usage;

/// What a turn of `calls` model calls to `model` cost.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct TurnPrice {
    /// Estimated cost in USD of the priced calls
    pub cost_usd: f64,
    /// Whether the calls had a price
    pub priced: bool,
    /// Calls with no known price
    pub unpriced_calls: u32,
}

/// The price of `loop_result`'s calls to `model`: priced when its list
/// price is known, nothing for a local model (free, not unpriced), and
/// every call unpriced otherwise.
pub(super) fn turn_price(model: &str, loop_result: &AgentLoopResult) -> TurnPrice {
    let calls = u32::try_from(loop_result.iterations).unwrap_or(u32::MAX);
    let usage = Usage {
        input_tokens: loop_result.total_input_tokens,
        output_tokens: loop_result.total_output_tokens,
        cache_creation_input_tokens: Some(loop_result.total_cache_creation_input_tokens),
        cache_read_input_tokens: Some(loop_result.total_cache_read_input_tokens),
    };
    price_of(model, &usage, calls)
}

fn price_of(model: &str, usage: &Usage, calls: u32) -> TurnPrice {
    let unpriced = TurnPrice {
        cost_usd: 0.0,
        priced: false,
        unpriced_calls: 0,
    };
    if calls == 0 || model.is_empty() || backend_for(model) == ModelBackend::Local {
        return unpriced;
    }
    match estimate_cost_usd(model, usage) {
        Some(cost_usd) => TurnPrice {
            cost_usd,
            priced: true,
            ..unpriced
        },
        None => {
            note_unpriced_model(model);
            TurnPrice {
                unpriced_calls: calls,
                ..unpriced
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage() -> Usage {
        Usage {
            input_tokens: 10_000,
            output_tokens: 1_000,
            cache_creation_input_tokens: Some(0),
            cache_read_input_tokens: Some(0),
        }
    }

    #[test]
    fn a_known_model_is_priced_at_its_list_price() {
        let price = price_of("claude-sonnet-4-5", &usage(), 3);
        let expected = estimate_cost_usd("claude-sonnet-4-5", &usage()).expect("a listed model");
        assert!(price.priced, "{price:?}");
        assert!(price.cost_usd > 0.0 && (price.cost_usd - expected).abs() < 1e-12);
        assert_eq!(price.unpriced_calls, 0);
    }

    #[test]
    fn a_local_model_is_free_and_an_unknown_one_unpriced() {
        let local = price_of("local/qwen3", &usage(), 2);
        assert_eq!((local.priced, local.unpriced_calls), (false, 0));
        let unknown = price_of("mystery-model-9000", &usage(), 2);
        assert_eq!((unknown.priced, unknown.unpriced_calls), (false, 2));
        assert!(!price_of("claude-sonnet-4-5", &usage(), 0).priced);
    }
}
