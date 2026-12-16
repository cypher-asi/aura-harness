//! Every model the harness lists, routes to or is known to be offered
//! has a list price, so the session cost never shows `+?` for it.

use super::support::usage;
use crate::model_catalog::*;

/// Every alias aura-gateway resolves (its
/// `providers/aliases.rs`), and the upstream names it answers with.
const ROUTER_MODELS: &[&str] = &[
    "aura-claude-fable-5-1",
    "aura-claude-mythos-5-1",
    "aura-claude-fable-5",
    "aura-claude-opus-5-5",
    "aura-claude-opus-5",
    "aura-claude-opus-4-8",
    "aura-claude-opus-4-7",
    "aura-claude-opus-4-6",
    "aura-claude-sonnet-4-6",
    "aura-claude-sonnet-5",
    "aura-claude-haiku-4-5",
    "aura-gpt-6-astra",
    "aura-gpt-6-sol",
    "aura-gpt-6-luna",
    "aura-gpt-5-6-sol",
    "aura-gpt-5-6-terra",
    "aura-gpt-5-6-luna",
    "aura-gpt-5-5",
    "aura-gpt-5-4",
    "aura-gpt-5-4-mini",
    "aura-gpt-5-4-nano",
    "aura-gpt-4.1",
    "aura-o3",
    "aura-o4-mini",
    "aura-grok-4-7",
    "aura-grok-4-6",
    "aura-grok-4-5",
    "aura-grok-4-3",
    "aura-grok-build-0-1",
    "grok-4.7",
    "grok-build-0.1",
    "grok-code-fast-1-0825",
    "aura-deepseek-v4-pro",
    "aura-deepseek-v4-flash",
    "accounts/fireworks/models/deepseek-v4-pro-0813",
    "accounts/fireworks/models/deepseek-v4-flash-0731",
    "aura-kimi-k3",
    "kimi-k3",
    "accounts/fireworks/models/kimi-k3",
    "aura-kimi-k2-5",
    "aura-kimi-k2-6",
    "aura-kimi-k2-7-code",
    "accounts/fireworks/models/kimi-k2p7-code",
    "accounts/fireworks/routers/kimi-k2p5-turbo",
    "accounts/fireworks/models/kimi-k2-thinking",
    "aura-oss-120b",
    "aura-qwen2-5-coder-7b",
    "aura-minimax-m3",
    "aura-minimax-m2-7",
    "aura-glm-5-1",
    "aura-glm-5-2",
    "aura-qwen3-6-plus",
    "aura-qwen3-7-plus",
    "aura-gemini-3-1-pro",
    "gemini-3.1-pro-preview",
    "aura-gemini-3-5-flash",
    "aura-gemini-3-flash",
    "gemini-3-flash-preview",
    "aura-gemini-3-1-flash-lite",
    "aura-gemini-2-5-pro",
    "aura-gemini-2-5-flash",
    "aura-gemini-2-5-flash-lite",
    "deepseek-chat",
    "deepseek-reasoner",
];

/// Models the Claude plan's Models API and the ChatGPT plan's Codex
/// listing have offered, as the selector names them.
const PLAN_MODELS: &[&str] = &[
    "claude/claude-opus-5-5",
    "claude/claude-sonnet-5-5",
    "claude/claude-haiku-5-5",
    "claude/claude-opus-4-1-20250805",
    "claude/claude-opus-4-20250514",
    "claude/claude-sonnet-4-5-20250929",
    "claude/claude-sonnet-4-20250514",
    "claude/claude-3-7-sonnet-20250219",
    "claude/claude-3-5-sonnet-20241022",
    "claude/claude-3-5-haiku-20241022",
    "claude/claude-3-haiku-20240307",
    "claude/claude-3-opus-20240229",
    "chatgpt/gpt-6.3-astra",
    "chatgpt/gpt-6.2-astra",
    "chatgpt/gpt-6.2-sol",
    "chatgpt/gpt-6.1-terra",
    "chatgpt/gpt-6-luna",
    "chatgpt/gpt-5.5",
    "chatgpt/gpt-5.4",
    "chatgpt/gpt-5.4-mini",
    "chatgpt/gpt-5.3-codex",
    "chatgpt/gpt-5.2-codex",
    "chatgpt/gpt-5.2",
    "chatgpt/gpt-5.1-codex-max",
    "chatgpt/gpt-5.1-codex-mini",
    "chatgpt/gpt-5.1-codex",
    "chatgpt/gpt-5-codex",
    "chatgpt/gpt-5",
    "chatgpt/codex-mini-latest",
];

fn assert_priced(model: &str) {
    let usage = usage(10_000, 2_000, 5_000, 1_000);
    let cost = estimate_cost_usd(model, &usage).unwrap_or_else(|| panic!("no price: {model}"));
    assert!(cost > 0.0, "{model}: {cost}");
}

#[test]
fn every_cloud_model_in_the_selector_has_a_price() {
    let options = catalog("local/qwen3:4b", &[]);
    let cloud: Vec<&ModelOption> = options
        .iter()
        .filter(|o| o.backend != ModelBackend::Local)
        .collect();
    assert!(cloud.len() >= 4, "{cloud:?}");
    for option in cloud {
        assert_priced(&option.id);
    }
}

#[test]
fn every_model_aura_gateway_routes_to_has_a_price() {
    for model in ROUTER_MODELS {
        assert_priced(model);
    }
}

#[test]
fn every_plan_model_has_a_price() {
    for model in PLAN_MODELS {
        assert_priced(model);
    }
}

#[test]
fn router_and_openrouter_routes_price_like_the_direct_model() {
    let usage = usage(10_000, 2_000, 5_000, 1_000);
    for (route, direct) in [
        ("aura-gemini-2-5-pro", "gemini-2.5-pro"),
        ("openrouter/google/gemini-2.5-pro", "gemini-2.5-pro"),
        ("openrouter/x-ai/grok-4.7", "grok-4.7"),
        ("openrouter/moonshotai/kimi-k3", "kimi-k3"),
    ] {
        assert_eq!(
            estimate_cost_usd(route, &usage),
            estimate_cost_usd(direct, &usage),
            "{route}"
        );
    }
}
