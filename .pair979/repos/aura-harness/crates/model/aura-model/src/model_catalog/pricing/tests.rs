use super::matching::{closest_price, exact_price, price_key};
use super::table::PRICES;
use super::*;
use std::collections::BTreeSet;

fn usage(input: u64, cache_write: u64, cache_read: u64, output: u64) -> Usage {
    Usage {
        input_tokens: input,
        output_tokens: output,
        cache_creation_input_tokens: Some(cache_write),
        cache_read_input_tokens: Some(cache_read),
    }
}

fn cost(model: &str, usage: &Usage) -> f64 {
    estimate_cost_usd(model, usage).unwrap_or_else(|| panic!("no price: {model}"))
}

fn assert_close(model: &str, actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "{model}: {actual} != {expected}"
    );
}

#[test]
fn table_names_are_model_keys_and_name_one_row_each() {
    let mut seen = BTreeSet::new();
    for name in PRICES.iter().flat_map(|row| row.names.iter()) {
        assert_eq!(model_key(name), *name, "not a model key: {name}");
        assert!(seen.insert(*name), "listed twice: {name}");
    }
}

#[test]
fn every_table_name_finds_its_own_row() {
    for row in PRICES {
        for name in row.names {
            assert_eq!(exact_price(name), Some(row.price), "{name}");
        }
    }
}

#[test]
fn table_prices_are_real_and_cache_reads_cost_no_more_than_input() {
    for row in PRICES {
        let p = row.price;
        let name = row.names.first().copied().unwrap_or_default();
        for rate in [p.input, p.output, p.cache_write, p.cache_read] {
            assert!(rate.is_finite() && rate >= 0.0, "{name}: {rate}");
        }
        assert!(p.cache_read <= p.input, "{name}: cache read over input");
        assert!(p.cache_write >= p.input, "{name}: cache write under input");
    }
}

/// One million tokens of each kind on its own, per model: the cost is
/// that kind's price per million.
#[test]
fn each_price_component_is_billed_at_its_rate() {
    let cases: &[(&str, [f64; 4])] = &[
        ("claude/claude-sonnet-4-6", [3.0, 15.0, 3.75, 0.3]),
        ("aura-claude-opus-5-5", [4.0, 20.0, 5.0, 0.2]),
        ("aura-gemini-3-1-pro", [2.0, 12.0, 2.0, 0.2]),
        ("aura-grok-4-7", [2.0, 6.0, 2.0, 0.5]),
        ("aura-kimi-k3", [3.0, 15.0, 3.0, 0.3]),
        ("aura-deepseek-v4-pro", [1.32, 3.96, 1.32, 0.044]),
        ("chatgpt/gpt-6.3-astra", [8.0, 40.0, 10.0, 0.4]),
    ];
    let million = 1_000_000;
    for (model, [input, output, cache_write, cache_read]) in cases {
        assert_close(model, cost(model, &usage(million, 0, 0, 0)), *input);
        assert_close(model, cost(model, &usage(0, 0, 0, million)), *output);
        assert_close(model, cost(model, &usage(0, million, 0, 0)), *cache_write);
        assert_close(model, cost(model, &usage(0, 0, million, 0)), *cache_read);
    }
}

#[test]
fn openai_shaped_cache_reads_are_billed_out_of_the_input() {
    // The ChatGPT route counts cached tokens inside `input_tokens`: a
    // fully cached prompt costs only the cache read rate.
    let million = 1_000_000;
    assert_close(
        "chatgpt/gpt-5.4",
        cost("chatgpt/gpt-5.4", &usage(million, 0, million, 0)),
        0.25,
    );
    assert_close(
        "aura-gpt-5-4",
        cost("aura-gpt-5-4", &usage(million, 0, 0, 0)),
        2.5,
    );
    assert_close(
        "aura-gpt-5-4",
        cost("aura-gpt-5-4", &usage(0, 0, 0, million)),
        15.0,
    );
}

#[test]
fn fireworks_paths_are_priced_as_their_model() {
    for (path, alias) in [
        ("accounts/fireworks/models/kimi-k2p5", "aura-kimi-k2-5"),
        (
            "accounts/fireworks/routers/kimi-k2p6-turbo",
            "kimi-k2-6-turbo",
        ),
        ("accounts/fireworks/models/glm-5p1", "aura-glm-5-1"),
        (
            "accounts/fireworks/models/minimax-m2p7",
            "aura-minimax-m2-7",
        ),
        (
            "accounts/fireworks/models/qwen2p5-coder-7b",
            "aura-qwen2-5-coder-7b",
        ),
        (
            "accounts/fireworks/models/deepseek-v4-pro-0813",
            "aura-deepseek-v4-pro",
        ),
        ("accounts/fireworks/models/gpt-oss-120b", "aura-oss-120b"),
    ] {
        let usage = usage(10_000, 0, 5_000, 1_000);
        assert_close(path, cost(path, &usage), cost(alias, &usage));
    }
    assert_eq!(price_key("glm-5p1"), "glm-5p1", "only Fireworks paths");
}

#[test]
fn unlisted_variants_are_priced_as_their_closest_relative() {
    let cases = [
        ("gemini-3.1-pro-preview", "gemini-3-1-pro"),
        ("gemini-3-flash-preview", "gemini-3-flash"),
        ("gemini-3-pro-preview", "gemini-3-1-pro"),
        ("chatgpt/gpt-5.1-codex-max-2026-01-01", "gpt-5-1"),
        ("chatgpt/gpt-5.4-codex", "gpt-5-4"),
        ("grok-code-fast-1-0825", "grok-build-0-1"),
        ("claude-opus-4-9", "claude-opus-4-8"),
        ("claude/claude-sonnet-4-7-20270101", "claude-sonnet-4-6"),
        ("gpt-5-3", "gpt-5-4"),
        ("gpt-5.3-mini", "gpt-5-4-mini"),
        ("kimi-k2-instruct-0905", "kimi-k2"),
    ];
    let usage = usage(10_000, 2_000, 5_000, 1_000);
    for (model, relative) in cases {
        assert_close(model, cost(model, &usage), cost(relative, &usage));
    }
}

#[test]
fn a_new_family_or_major_version_has_no_relative() {
    for key in [
        "claude-opus-9",
        "mystery-model-9000",
        "llama-4-scout",
        "gpt-7",
    ] {
        assert_eq!(closest_price(key), None, "{key}");
        assert_eq!(estimate_cost_usd(key, &usage(1, 0, 0, 1)), None, "{key}");
    }
}

#[test]
fn listed_price_and_supersedes_ignore_the_fallback() {
    // A guessed price must not make an unlisted model look newer and
    // cheaper than a listed one.
    assert!(estimate_cost_usd("claude-opus-4-9", &usage(1, 0, 0, 1)).is_some());
    assert!(!supersedes("claude-opus-4-9", "claude-opus-4-8"));
}

#[test]
fn gpt_6_3_astra_supersedes_gpt_6_2_astra_at_its_list_price() {
    // Same price, later version: Gate sends frontier work to 6.3 Astra.
    assert!(supersedes("chatgpt/gpt-6.3-astra", "chatgpt/gpt-6.2-astra"));
    assert!(!supersedes(
        "chatgpt/gpt-6.2-astra",
        "chatgpt/gpt-6.3-astra"
    ));
}

#[test]
fn an_unpriced_model_is_logged_once_and_a_local_one_never() {
    let model = "pricing-test-unlisted-model";
    assert!(note_unpriced_model(model));
    assert!(!note_unpriced_model(model));
    assert!(!note_unpriced_model("local/qwen3:4b"));
    assert!(!note_unpriced_model(" "));
}
