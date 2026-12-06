//! The anthropic rate cards.

use super::{group, rate, RateGroup};
use crate::pricing::{LlmPricing, SONNET_5_PRICING};

const SONNET: LlmPricing = rate(300, 1500); // $3 in, $15 out per 1M
const OPUS: LlmPricing = rate(500, 2500); // $5 / $25
const OPUS_5_5: LlmPricing = rate(400, 2000); // $4 / $20
const FABLE: LlmPricing = rate(1000, 5000); // $10 / $50
const HAIKU: LlmPricing = rate(100, 500); // $1 / $5

/// Anthropic Claude models at vendor/base rates, current and legacy IDs.
pub(super) const RATES: &[RateGroup] = &[
    group(
        "anthropic",
        SONNET,
        &[
            "claude-sonnet-4-6",
            "aura-claude-sonnet-4-6",
            // Legacy model IDs (backward compatibility)
            "claude-3-5-sonnet",
            "claude-3-5-sonnet-20241022",
        ],
    ),
    group(
        "anthropic",
        SONNET_5_PRICING,
        &["claude-sonnet-5", "aura-claude-sonnet-5"],
    ),
    group(
        "anthropic",
        FABLE,
        &[
            "claude-fable-5-1",
            "aura-claude-fable-5-1",
            "claude-mythos-5-1",
            "aura-claude-mythos-5-1",
            "claude-fable-5",
            "aura-claude-fable-5",
        ],
    ),
    group(
        "anthropic",
        OPUS_5_5,
        &["claude-opus-5-5", "aura-claude-opus-5-5"],
    ),
    group(
        "anthropic",
        OPUS,
        &[
            "claude-opus-5",
            "claude-opus-4-6",
            "claude-opus-4-7",
            "claude-opus-4-8",
            "aura-claude-opus-4-7",
            "aura-claude-opus-4-8",
            "aura-claude-opus-5",
            "aura-claude-opus-4-6",
        ],
    ),
    group(
        "anthropic",
        HAIKU,
        &[
            "claude-haiku-4-5-20251001",
            "claude-haiku-4-5",
            "aura-claude-haiku-4-5",
        ],
    ),
    group("anthropic", rate(25, 125), &["claude-3-haiku"]),
    group("anthropic", rate(1500, 7500), &["claude-3-opus"]),
];
