//! The list price of every model aura offers or routes to, on every
//! provider: the one table the session cost, Gate and the comparisons
//! price calls with.
//!
//! Prices are USD per million tokens at the standard short-context tier:
//! uncached input, output, cache write and cache read. Where a provider
//! publishes no cache write price (OpenAI, Google, xAI, Fireworks,
//! Moonshot) writes cost the input price; where it publishes no cache
//! read discount, reads cost the input price too. Anthropic cache writes
//! are the 5-minute rate.
//!
//! Table as of 2026-12-13. Sources, the providers' published prices:
//!
//! - Anthropic: <https://www.anthropic.com/pricing#api>
//! - OpenAI: <https://openai.com/api/pricing>
//! - Google: <https://ai.google.dev/gemini-api/docs/pricing>
//! - xAI: <https://docs.x.ai/docs/models>
//! - Fireworks (Kimi, DeepSeek, GLM, MiniMax, Qwen, gpt-oss as aura-gateway
//!   serves them): <https://fireworks.ai/pricing>
//! - Moonshot: <https://platform.moonshot.ai/docs/pricing/chat>
//! - DeepSeek: <https://api-docs.deepseek.com/quick_start/pricing>
//!
//! The router models' rows match the rate cards aura-gateway bills with
//! (`repos/aura-gateway/crates/domain/proxy/src/billing/rates.rs`), before
//! its markup. When a provider changes a price, change it in both.
//!
//! Names are [`model_key`](super::super::model_key)s: lowercase, `.` as
//! `-`, without route or `aura-` prefix. A name also covers its dated
//! snapshots; [`super::matching`] finds the row of any other spelling.

use super::Price;

/// One model and every name it goes by.
pub(super) struct PriceRow {
    /// The model's names, the upstream name first
    pub names: &'static [&'static str],
    /// Its list price
    pub price: Price,
}

const fn row(names: &'static [&'static str], price: Price) -> PriceRow {
    PriceRow { names, price }
}

/// USD per million tokens: input, output, cache write, cache read.
const fn usd(input: f64, output: f64, cache_write: f64, cache_read: f64) -> Price {
    Price {
        input,
        output,
        cache_write,
        cache_read,
    }
}

/// Every priced model, grouped by the provider that publishes its price.
pub(super) const PRICES: &[PriceRow] = &[
    // Anthropic
    row(&["claude-fable-5-1"], usd(10.0, 50.0, 12.5, 0.25)),
    row(&["claude-fable-5"], usd(10.0, 50.0, 12.5, 1.0)),
    row(&["claude-mythos-5-1"], usd(10.0, 50.0, 12.5, 0.25)),
    row(&["claude-mythos-5"], usd(10.0, 50.0, 12.5, 1.0)),
    row(&["claude-opus-5-5"], usd(4.0, 20.0, 5.0, 0.2)),
    row(&["claude-opus-5"], usd(5.0, 25.0, 6.25, 0.5)),
    row(&["claude-opus-4-8"], usd(5.0, 25.0, 6.25, 0.5)),
    row(&["claude-opus-4-7"], usd(5.0, 25.0, 6.25, 0.5)),
    row(&["claude-opus-4-6"], usd(5.0, 25.0, 6.25, 0.5)),
    row(&["claude-opus-4-5"], usd(5.0, 25.0, 6.25, 0.5)),
    row(&["claude-opus-4-1"], usd(15.0, 75.0, 18.75, 1.5)),
    row(&["claude-opus-4"], usd(15.0, 75.0, 18.75, 1.5)),
    row(&["claude-3-opus"], usd(15.0, 75.0, 18.75, 1.5)),
    row(&["claude-sonnet-5-5"], usd(2.0, 10.0, 2.5, 0.1)),
    row(&["claude-sonnet-5"], usd(2.0, 10.0, 2.5, 0.2)),
    row(&["claude-sonnet-4-6"], usd(3.0, 15.0, 3.75, 0.3)),
    row(&["claude-sonnet-4-5"], usd(3.0, 15.0, 3.75, 0.3)),
    row(&["claude-sonnet-4"], usd(3.0, 15.0, 3.75, 0.3)),
    row(&["claude-3-7-sonnet"], usd(3.0, 15.0, 3.75, 0.3)),
    row(&["claude-3-5-sonnet"], usd(3.0, 15.0, 3.75, 0.3)),
    row(&["claude-haiku-5-5"], usd(0.1, 0.5, 0.125, 0.01)),
    row(&["claude-haiku-4-5"], usd(1.0, 5.0, 1.25, 0.1)),
    row(&["claude-3-5-haiku"], usd(0.8, 4.0, 1.0, 0.08)),
    row(&["claude-3-haiku"], usd(0.25, 1.25, 0.3, 0.03)),
    // OpenAI
    row(&["gpt-6-3-astra"], usd(8.0, 40.0, 10.0, 0.4)),
    row(&["gpt-6-2-astra"], usd(8.0, 40.0, 10.0, 0.4)),
    row(&["gpt-6-2-sol"], usd(2.0, 10.0, 2.5, 0.1)),
    row(&["gpt-6-astra"], usd(10.0, 50.0, 12.5, 1.0)),
    row(&["gpt-6-1-sol"], usd(2.0, 10.0, 2.5, 0.1)),
    row(&["gpt-6-1-terra"], usd(1.0, 5.0, 1.25, 0.05)),
    row(&["gpt-6-sol"], usd(2.0, 10.0, 2.5, 0.2)),
    row(&["gpt-6-luna"], usd(0.1, 0.5, 0.125, 0.01)),
    row(&["gpt-5-6-sol", "gpt-5-6"], usd(4.0, 20.0, 5.0, 0.4)),
    row(&["gpt-5-6-terra"], usd(2.0, 12.0, 2.5, 0.2)),
    row(&["gpt-5-6-luna"], usd(0.2, 1.2, 0.25, 0.02)),
    row(&["gpt-5-5-pro"], usd(30.0, 180.0, 30.0, 30.0)),
    row(&["gpt-5-5"], usd(5.0, 30.0, 5.0, 0.5)),
    row(&["gpt-5-4-pro"], usd(30.0, 180.0, 30.0, 30.0)),
    row(&["gpt-5-4-mini"], usd(0.75, 4.5, 0.75, 0.075)),
    row(&["gpt-5-4-nano"], usd(0.2, 1.25, 0.2, 0.02)),
    row(&["gpt-5-4"], usd(2.5, 15.0, 2.5, 0.25)),
    row(&["gpt-5-3-codex"], usd(1.75, 14.0, 1.75, 0.175)),
    row(&["gpt-5-2-pro"], usd(21.0, 168.0, 21.0, 21.0)),
    row(&["gpt-5-2-codex"], usd(1.75, 14.0, 1.75, 0.175)),
    row(&["gpt-5-2"], usd(1.75, 14.0, 1.75, 0.175)),
    row(&["gpt-5-1-codex-mini"], usd(0.25, 2.0, 0.25, 0.025)),
    row(&["gpt-5-1-codex-max"], usd(1.25, 10.0, 1.25, 0.125)),
    row(&["gpt-5-1-codex"], usd(1.25, 10.0, 1.25, 0.125)),
    row(&["gpt-5-1"], usd(1.25, 10.0, 1.25, 0.125)),
    row(&["gpt-5-codex"], usd(1.25, 10.0, 1.25, 0.125)),
    row(&["gpt-5-pro"], usd(15.0, 120.0, 15.0, 15.0)),
    row(&["gpt-5-mini"], usd(0.25, 2.0, 0.25, 0.025)),
    row(&["gpt-5-nano"], usd(0.05, 0.4, 0.05, 0.005)),
    row(&["gpt-5"], usd(1.25, 10.0, 1.25, 0.125)),
    row(&["codex-mini-latest"], usd(1.5, 6.0, 1.5, 0.375)),
    row(&["gpt-4-1"], usd(2.0, 8.0, 2.0, 0.5)),
    row(&["gpt-4-1-mini"], usd(0.4, 1.6, 0.4, 0.1)),
    row(&["gpt-4-1-nano"], usd(0.1, 0.4, 0.1, 0.025)),
    row(&["gpt-4o"], usd(2.5, 10.0, 2.5, 1.25)),
    row(&["gpt-4o-mini"], usd(0.15, 0.6, 0.15, 0.075)),
    row(&["o3-pro"], usd(20.0, 80.0, 20.0, 20.0)),
    row(&["o3"], usd(2.0, 8.0, 2.0, 0.5)),
    row(&["o4-mini"], usd(1.1, 4.4, 1.1, 0.275)),
    row(&["o3-mini"], usd(1.1, 4.4, 1.1, 0.55)),
    row(&["o1"], usd(15.0, 60.0, 15.0, 7.5)),
    // Google
    row(&["gemini-3-1-pro"], usd(2.0, 12.0, 2.0, 0.2)),
    row(&["gemini-3-5-flash"], usd(1.5, 9.0, 1.5, 0.15)),
    row(&["gemini-3-flash"], usd(0.5, 3.0, 0.5, 0.05)),
    row(&["gemini-3-1-flash-lite"], usd(0.25, 1.5, 0.25, 0.025)),
    row(&["gemini-2-5-pro"], usd(1.25, 10.0, 1.25, 0.125)),
    row(&["gemini-2-5-flash"], usd(0.3, 2.5, 0.3, 0.03)),
    row(&["gemini-2-5-flash-lite"], usd(0.1, 0.4, 0.1, 0.01)),
    // xAI
    row(&["grok-4-7"], usd(2.0, 6.0, 2.0, 0.5)),
    row(&["grok-4-6"], usd(2.0, 6.0, 2.0, 0.5)),
    row(&["grok-4-5"], usd(2.0, 6.0, 2.0, 0.3)),
    row(&["grok-4-3"], usd(1.25, 2.5, 1.25, 0.2)),
    row(
        &["grok-build-0-1", "grok-code-fast-1", "grok-code-fast"],
        usd(1.0, 2.0, 1.0, 0.2),
    ),
    // Moonshot (first party, and Fireworks at the same rate)
    row(&["kimi-k3"], usd(3.0, 15.0, 3.0, 0.3)),
    // Fireworks
    row(&["kimi-k2-7-code"], usd(0.95, 4.0, 0.95, 0.19)),
    row(&["kimi-k2-6-turbo"], usd(2.0, 8.0, 2.0, 1.0)),
    row(&["kimi-k2-6"], usd(0.95, 4.0, 0.95, 0.16)),
    row(&["kimi-k2-5-turbo"], usd(0.99, 4.94, 0.99, 0.495)),
    row(&["kimi-k2-5"], usd(0.6, 3.0, 0.6, 0.1)),
    row(&["kimi-k2"], usd(0.6, 2.5, 0.6, 0.3)),
    row(&["deepseek-v4-pro"], usd(1.32, 3.96, 1.32, 0.044)),
    row(&["deepseek-v4-flash"], usd(0.22, 0.66, 0.22, 0.007)),
    row(&["gpt-oss-120b", "oss-120b"], usd(0.15, 0.6, 0.15, 0.015)),
    row(&["qwen2-5-coder-7b"], usd(0.2, 0.2, 0.2, 0.2)),
    row(&["qwen3-7-plus"], usd(0.4, 1.6, 0.4, 0.08)),
    row(&["qwen3-6-plus"], usd(0.5, 3.0, 0.5, 0.1)),
    row(&["minimax-m3"], usd(0.3, 1.2, 0.3, 0.06)),
    row(&["minimax-m2-7"], usd(0.3, 1.2, 0.3, 0.06)),
    row(&["glm-5-2"], usd(1.4, 4.4, 1.4, 0.14)),
    row(&["glm-5-1"], usd(1.4, 4.4, 1.4, 0.26)),
    // DeepSeek (first party)
    row(
        &["deepseek-chat", "deepseek-reasoner"],
        usd(0.14, 0.28, 0.14, 0.0028),
    ),
];
