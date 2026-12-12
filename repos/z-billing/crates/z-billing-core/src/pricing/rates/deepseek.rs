//! The deepseek rate cards.

use super::{group, rate, RateGroup};

/// `DeepSeek` models, direct and hosted by Fireworks.
pub(super) const RATES: &[RateGroup] = &[
    // DeepSeek direct API models at cache-miss/base input rates. Callers
    // can send cost_cents when DeepSeek returns cache hit/miss token
    // details. The direct Pro input rate is $0.435/M; the integer Z-credit
    // fallback rounds that to 44 cents. aura-gateway reports exact
    // cache-aware cost.
    group(
        "deepseek",
        rate(44, 87),
        &["deepseek-v4-pro", "deepseek/deepseek-v4-pro"],
    ),
    group(
        "deepseek",
        rate(14, 28),
        &[
            "deepseek-v4-flash",
            "deepseek/deepseek-v4-flash",
            "deepseek-chat",
            "deepseek-reasoner",
        ],
    ),
    // Aura's DeepSeek V4 aliases are hosted by Fireworks at its published
    // serverless rates, which differ from DeepSeek's direct Pro price. The
    // `deepseek` entries are for older routers that attributed the aliases
    // to the model maker rather than their actual Fireworks host.
    group(
        "fireworks",
        rate(174, 348),
        &[
            "aura-deepseek-v4-pro",
            "accounts/fireworks/models/deepseek-v4-pro",
        ],
    ),
    group("deepseek", rate(174, 348), &["aura-deepseek-v4-pro"]),
    group(
        "fireworks",
        rate(14, 28),
        &[
            "aura-deepseek-v4-flash",
            "accounts/fireworks/models/deepseek-v4-flash",
        ],
    ),
    group("deepseek", rate(14, 28), &["aura-deepseek-v4-flash"]),
];
