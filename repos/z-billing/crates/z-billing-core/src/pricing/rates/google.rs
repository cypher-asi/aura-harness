//! The google rate cards.

use super::{group, rate, RateGroup};

/// Google Gemini chat models at vendor/base rates (credits = USD/1M tokens
/// x 100; 1 Z = $0.01). Pro tiers use the flat (<=200k prompt) rate. Each
/// model is registered under both its branded `aura-gemini-*` alias (what
/// aura-gateway sends) and the raw upstream model name (what the streaming
/// path may report).
pub(super) const RATES: &[RateGroup] = &[
    group(
        "google",
        rate(200, 1200),
        &["aura-gemini-3-1-pro", "gemini-3.1-pro-preview"],
    ),
    group(
        "google",
        rate(150, 900),
        &["aura-gemini-3-5-flash", "gemini-3.5-flash"],
    ),
    group(
        "google",
        rate(50, 300),
        &["aura-gemini-3-flash", "gemini-3-flash-preview"],
    ),
    group(
        "google",
        rate(25, 150),
        &["aura-gemini-3-1-flash-lite", "gemini-3.1-flash-lite"],
    ),
    group(
        "google",
        rate(125, 1000),
        &["aura-gemini-2-5-pro", "gemini-2.5-pro"],
    ),
    group(
        "google",
        rate(30, 250),
        &["aura-gemini-2-5-flash", "gemini-2.5-flash"],
    ),
    group(
        "google",
        rate(10, 40),
        &["aura-gemini-2-5-flash-lite", "gemini-2.5-flash-lite"],
    ),
];
