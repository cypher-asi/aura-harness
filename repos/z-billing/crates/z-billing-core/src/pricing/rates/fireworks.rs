//! The fireworks rate cards.

use super::{group, rate, RateGroup};

/// Fireworks-hosted open-weight models at vendor/base rates.
pub(super) const RATES: &[RateGroup] = &[
    group(
        "fireworks",
        rate(60, 300),
        &["aura-kimi-k2-5", "accounts/fireworks/models/kimi-k2p5"],
    ),
    group(
        "fireworks",
        rate(99, 494),
        &[
            "accounts/fireworks/models/kimi-k2p5-turbo",
            "accounts/fireworks/routers/kimi-k2p5-turbo",
        ],
    ),
    group(
        "fireworks",
        rate(95, 400),
        &[
            "aura-kimi-k2-6",
            "accounts/fireworks/models/kimi-k2p6",
            "aura-kimi-k2-7-code",
            "accounts/fireworks/models/kimi-k2p7-code",
        ],
    ),
    group(
        "fireworks",
        rate(200, 800),
        &[
            "accounts/fireworks/models/kimi-k2p6-turbo",
            "accounts/fireworks/routers/kimi-k2p6-turbo",
        ],
    ),
    group(
        "fireworks",
        rate(60, 250),
        &[
            "accounts/fireworks/models/kimi-k2-thinking",
            "accounts/fireworks/models/kimi-k2-instruct-0905",
        ],
    ),
    group(
        "fireworks",
        rate(15, 60),
        &["aura-oss-120b", "accounts/fireworks/models/gpt-oss-120b"],
    ),
];

/// More Fireworks-hosted open-weight models. Gemma variants are
/// tier-priced by Fireworks (uniform input/output, no cached-input
/// discount), so input and output rates match.
pub(super) const MORE_RATES: &[RateGroup] = &[
    group(
        "fireworks",
        rate(30, 120),
        &[
            "aura-minimax-m3",
            "accounts/fireworks/models/minimax-m3",
            "aura-minimax-m2-7",
            "accounts/fireworks/models/minimax-m2p7",
        ],
    ),
    group(
        "fireworks",
        rate(140, 440),
        &[
            "aura-glm-5-1",
            "accounts/fireworks/models/glm-5p1",
            "aura-glm-5-2",
            "accounts/fireworks/models/glm-5p2",
        ],
    ),
    group(
        "fireworks",
        rate(50, 300),
        &[
            "aura-qwen3-6-plus",
            "accounts/fireworks/models/qwen3p6-plus",
        ],
    ),
    group(
        "fireworks",
        rate(40, 160),
        &[
            "aura-qwen3-7-plus",
            "accounts/fireworks/models/qwen3p7-plus",
        ],
    ),
    group(
        "fireworks",
        rate(90, 90),
        &[
            "aura-gemma-4-31b",
            "accounts/fireworks/models/gemma-4-31b-it",
        ],
    ),
    group(
        "fireworks",
        rate(50, 50),
        &[
            "aura-gemma-4-26b-a4b",
            "accounts/fireworks/models/gemma-4-26b-a4b-it",
        ],
    ),
];
