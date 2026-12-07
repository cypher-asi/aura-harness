//! Recover an estimate for a legacy node checkpoint only when its saved
//! model, provider-shaped tokens and request count determine the price.

use crate::session_checkpoint::SessionUsage;
use aura_model::model_catalog::{
    backend_for, billed_tokens, estimate_billed_total_usd, ModelBackend,
};
use aura_model::Usage;

/// `usage` priced at its one model's list price when nothing priced it.
pub(crate) fn priced_copy(usage: &SessionUsage) -> SessionUsage {
    // A legacy node omitted pricing entirely. A newer one may have
    // lacked a price for every call that our catalog now knows. Never
    // apply a whole-session price to a partial or nonzero subtotal.
    let unpriced_copy = !usage.per_call
        && usage.calls > 0
        && !usage.priced
        && usage.cost_usd == 0.0
        && (usage.unpriced_calls == 0 || usage.unpriced_calls == usage.calls);
    if !unpriced_copy {
        return usage.clone();
    }
    let unresolved = || SessionUsage {
        unpriced_calls: usage.calls,
        ..usage.clone()
    };
    let [model] = usage.models.as_slice() else {
        return unresolved();
    };
    if backend_for(model) == ModelBackend::Local {
        return usage.clone();
    }
    let raw = Usage {
        input_tokens: usage.input_tokens,
        output_tokens: usage.output_tokens,
        cache_creation_input_tokens: Some(usage.cache_write_tokens),
        cache_read_input_tokens: Some(usage.cache_read_tokens),
    };
    if raw.input_tokens == 0
        && raw.output_tokens == 0
        && usage.cache_read_tokens == 0
        && usage.cache_write_tokens == 0
    {
        return unresolved();
    }
    match estimate_billed_total_usd(model, billed_tokens(model, &raw), usage.calls) {
        Some(cost_usd) => SessionUsage {
            cost_usd,
            priced: true,
            unpriced_calls: 0,
            ..usage.clone()
        },
        None => unresolved(),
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
    fn retry_only_a_wholly_unpriced_history() {
        let history = SessionUsage {
            unpriced_calls: 3,
            ..copied(&["gpt-5"])
        };
        let priced = priced_copy(&history);
        assert_eq!(
            priced,
            SessionUsage {
                cost_usd: 0.04, // 20k input at $1.25/M, 1.5k output at $10/M
                priced: true,
                unpriced_calls: 0,
                ..history.clone()
            }
        );
        assert_eq!(priced_copy(&priced), priced);
        for partial in [
            SessionUsage {
                unpriced_calls: 1,
                ..history.clone()
            },
            SessionUsage {
                cost_usd: 0.01,
                ..history
            },
        ] {
            assert_eq!(priced_copy(&partial), partial);
        }
    }

    #[test]
    fn local_mixed_and_unknown_copies_are_not_given_a_price() {
        let local = copied(&["local/qwen3"]);
        assert_eq!(priced_copy(&local), local);
        let mixed = copied(&["claude-sonnet-4-5", "gpt-5"]);
        assert_eq!(priced_copy(&mixed).unpriced_calls, mixed.calls);
        let unknown = priced_copy(&copied(&["mystery-model-9000"]));
        assert_eq!((unknown.priced, unknown.unpriced_calls), (false, 3));
        let none = SessionUsage::default();
        assert_eq!(priced_copy(&none), none);
    }
}
