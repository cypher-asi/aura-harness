//! The xai rate cards.

use super::{group, rate, RateGroup};

/// xAI Grok chat models at vendor/base rates. Cache-aware usage can be
/// reported with precomputed `cost_cents` by aura-gateway; these base rates
/// cover quotes, reserves, and fallback usage calculation.
pub(super) const RATES: &[RateGroup] = &[
    group(
        "xai",
        rate(200, 600),
        &[
            "aura-grok-4-7",
            "grok-4.7",
            "xai/grok-4.7",
            "aura-grok-4-6",
            "grok-4.6",
            "xai/grok-4.6",
            "aura-grok-4-5",
            "grok-4.5",
            "xai/grok-4.5",
        ],
    ),
    group(
        "xai",
        rate(125, 250),
        &["aura-grok-4-3", "grok-4.3", "xai/grok-4.3"],
    ),
    group(
        "xai",
        rate(100, 200),
        &[
            "aura-grok-build-0-1",
            "grok-build-0.1",
            "xai/grok-build-0.1",
            "grok-code-fast",
            "xai/grok-code-fast",
            "grok-code-fast-1",
            "xai/grok-code-fast-1",
            "grok-code-fast-1-0825",
            "xai/grok-code-fast-1-0825",
        ],
    ),
];
