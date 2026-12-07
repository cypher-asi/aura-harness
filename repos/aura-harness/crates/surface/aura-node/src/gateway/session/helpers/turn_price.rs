//! Checkpoint usage from the same completed calls the node reports live.

use aura_agent::{checkpoint::SessionUsage, AgentLoopResult, ModelCallNotice};
use aura_gate_compare::{CostEvidence, ModelCall};
use aura_model::Usage;

#[derive(Default)]
pub(in crate::gateway::session) struct TurnUsage {
    usage: SessionUsage,
    // Loop totals use provider-reported input, not the checkpoint's uncached input.
    raw_input: u64,
}

impl TurnUsage {
    pub(super) fn record(&mut self, notice: ModelCallNotice) {
        self.raw_input += notice.input_tokens;
        let call = ModelCall {
            model: notice.model,
            route: notice.route,
            purpose: None,
            cost: CostEvidence::Tokens,
            usage: Usage {
                input_tokens: notice.input_tokens,
                output_tokens: notice.output_tokens,
                cache_creation_input_tokens: notice.cache_creation_input_tokens,
                cache_read_input_tokens: notice.cache_read_input_tokens,
            },
        };
        let tokens = call.billed_tokens();
        let cost = call.estimate_cost_usd();
        self.usage.add(&SessionUsage {
            calls: 1,
            per_call: true,
            input_tokens: tokens.uncached_input,
            cache_write_tokens: tokens.cache_write,
            cache_read_tokens: tokens.cache_read,
            output_tokens: tokens.output,
            cost_usd: cost.unwrap_or_default(),
            priced: cost.is_some(),
            unpriced_calls: u32::from(call.list_price().is_none()),
            models: vec![call.model],
            context_tokens: tokens.uncached_input + tokens.cache_read + tokens.cache_write,
        });
    }

    pub(in crate::gateway::session) fn finish(mut self, result: &AgentLoopResult) -> SessionUsage {
        // Debug notices can be dropped. Keep only the residual, without assuming
        // which route served it or that a multi-call prompt is one billable call.
        let usage = &mut self.usage;
        usage.per_call = true;
        let input = result.total_input_tokens.saturating_sub(self.raw_input);
        let read = result
            .total_cache_read_input_tokens
            .saturating_sub(usage.cache_read_tokens);
        let write = result
            .total_cache_creation_input_tokens
            .saturating_sub(usage.cache_write_tokens);
        let output = result
            .total_output_tokens
            .saturating_sub(usage.output_tokens);
        let missing = u32::try_from(result.iterations)
            .unwrap_or(u32::MAX)
            .saturating_sub(usage.calls);
        let residual = input > 0 || read > 0 || write > 0 || output > 0;
        let missing = missing.max(u32::from(residual));
        usage.calls = usage.calls.saturating_add(missing);
        usage.unpriced_calls = usage.unpriced_calls.saturating_add(missing);
        // Without an endpoint, raw input might already include the cache hits.
        usage.input_tokens += input.saturating_sub(read);
        usage.cache_read_tokens += read;
        usage.cache_write_tokens += write;
        usage.output_tokens += output;
        usage.context_tokens = result.estimated_context_tokens;
        self.usage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkpoint_prices_observed_routes_and_splits_cached_input_per_call() {
        let mut turn = TurnUsage::default();
        for route in ["local/gpt-5", "gpt-5"] {
            turn.record(ModelCallNotice {
                model: "gpt-5".into(),
                route: Some(route.into()),
                input_tokens: 100,
                cache_read_input_tokens: Some(40),
                ..Default::default()
            });
        }
        let usage = turn.finish(&AgentLoopResult {
            iterations: 3,
            total_input_tokens: 220,
            total_cache_read_input_tokens: 90,
            ..Default::default()
        });
        assert_eq!((usage.calls, usage.unpriced_calls), (3, 1));
        assert_eq!((usage.input_tokens, usage.cache_read_tokens), (170, 90));
        assert_eq!(usage.models, ["gpt-5"]);
        assert!(usage.priced);
        assert!((usage.cost_usd - (60.0 * 1.25 + 40.0 * 0.125) / 1e6).abs() < 1e-12);
    }
}
