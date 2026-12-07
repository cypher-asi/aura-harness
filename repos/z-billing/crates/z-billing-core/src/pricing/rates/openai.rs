//! The openai rate cards.

use super::{group, rate, RateGroup};

/// `OpenAI` GPT models at vendor/base rates, with their `openai/` and
/// `aura-` aliases.
pub(super) const RATES: &[RateGroup] = &[
    group("openai", rate(250, 1000), &["gpt-4o"]),
    group("openai", rate(15, 60), &["gpt-4o-mini"]),
    group(
        "openai",
        rate(1000, 5000),
        &["gpt-6-astra", "openai/gpt-6-astra", "aura-gpt-6-astra"],
    ),
    group(
        "openai",
        rate(200, 1000),
        &["gpt-6-sol", "openai/gpt-6-sol", "aura-gpt-6-sol"],
    ),
    group(
        "openai",
        rate(10, 50),
        &["gpt-6-luna", "openai/gpt-6-luna", "aura-gpt-6-luna"],
    ),
    group(
        "openai",
        rate(400, 2000),
        &[
            "gpt-5.6",
            "gpt-5.6-sol",
            "openai/gpt-5.6",
            "openai/gpt-5.6-sol",
            "aura-gpt-5-6-sol",
        ],
    ),
    group(
        "openai",
        rate(200, 1200),
        &[
            "gpt-5.6-terra",
            "openai/gpt-5.6-terra",
            "aura-gpt-5-6-terra",
        ],
    ),
    group(
        "openai",
        rate(20, 120),
        &["gpt-5.6-luna", "openai/gpt-5.6-luna", "aura-gpt-5-6-luna"],
    ),
    group(
        "openai",
        rate(250, 1500),
        &["gpt-5.4", "openai/gpt-5.4", "aura-gpt-5-4"],
    ),
    group(
        "openai",
        rate(500, 3000),
        &["gpt-5.5", "openai/gpt-5.5", "aura-gpt-5-5"],
    ),
    group(
        "openai",
        rate(75, 450),
        &["gpt-5.4-mini", "aura-gpt-5-4-mini"],
    ),
    group(
        "openai",
        rate(20, 125),
        &["gpt-5.4-nano", "aura-gpt-5-4-nano"],
    ),
];
