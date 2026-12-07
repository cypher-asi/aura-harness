//! Session totals copied from a cloud machine whose node priced nothing.
//!
//! Nodes built before they priced their turns kept the tokens of a
//! session but no cost, so every cloud agent read "Not priced". A copy
//! that made calls, holds no price and no unpriced call, and went to one
//! model is priced here at that model's list price; list prices are
//! linear in tokens, so the summed tokens price the same as each call.
//! A copy of several models can't be split between them and is left as
//! it is, as is a local model's, which is free.

use crate::session_checkpoint::SessionUsage;
use aura_gate::compare::ModelCall;
use aura_model::Usage;

/// `usage` priced at its one model's list price when nothing priced it.
pub(crate) fn priced_copy(usage: &SessionUsage) -> SessionUsage {
    let unpriced_copy = usage.calls > 0 && !usage.priced && usage.unpriced_calls == 0;
    let [model] = usage.models.as_slice() else {
        return usage.clone();
    };
    if !unpriced_copy {
        return usage.clone();
    }
    let call = ModelCall {
        model: model.clone(),
        route: None,
        purpose: None,
        usage: Usage {
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cache_creation_input_tokens: Some(usage.cache_write_tokens),
            cache_read_input_tokens: Some(usage.cache_read_tokens),
        },
    };
    match (call.estimate_cost_usd(), call.list_price()) {
        (Some(cost_usd), _) => SessionUsage {
            cost_usd,
            priced: true,
            ..usage.clone()
        },
        // Free (a local model): nothing to add.
        (None, Some(_)) => usage.clone(),
        (None, None) => SessionUsage {
            unpriced_calls: usage.calls,
            ..usage.clone()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copied(models: &[&str]) -> SessionUsage {
        SessionUsage {
            calls: 3,
            input_tokens: 20_000,
            output_tokens: 1_500,
            models: models.iter().map(|m| (*m).to_string()).collect(),
            ..SessionUsage::default()
        }
    }

    #[test]
    fn a_single_model_copy_is_priced_at_its_list_price() {
        let priced = priced_copy(&copied(&["claude-sonnet-4-5"]));
        assert!(priced.priced && priced.cost_usd > 0.0, "{priced:?}");
        assert_eq!(priced.unpriced_calls, 0);
        assert_eq!(priced_copy(&priced), priced, "priced once");
    }

    #[test]
    fn local_mixed_and_unknown_copies_are_not_given_a_price() {
        let local = copied(&["local/qwen3"]);
        assert_eq!(priced_copy(&local), local);
        let mixed = copied(&["claude-sonnet-4-5", "gpt-5"]);
        assert_eq!(priced_copy(&mixed), mixed);
        let unknown = priced_copy(&copied(&["mystery-model-9000"]));
        assert_eq!((unknown.priced, unknown.unpriced_calls), (false, 3));
        let none = SessionUsage::default();
        assert_eq!(priced_copy(&none), none);
    }
}
