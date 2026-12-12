---
name: Real model costs, no +?
overview: Make the session cost line price every model the harness offers or routes to, with one pricing table in aura-model, a closest-family fallback for unknown ids, a one-time log of ids nothing matches, and tests.
created_at: 2026-12-08T17:36:20Z
author: aa05fd3ea42b0a89f0ad88a93d45cf7ead73f1a61bad1e3be5b5588e940c120d
model: claude/claude-opus-5-5
machine: aura-rus714-aa05
todos:
- id: table
  content: Split pricing.rs into pricing/{mod,table,matching}.rs with the full multi-provider table and sources
  status: pending
- id: match
  content: Closest-family fallback and one-time unknown-model log; wire into ModelCall and node turn price
  status: pending
- id: tests
  content: Coverage, per-component calculation and fallback tests; fix existing tests
  status: pending
- id: ship
  content: fmt, clippy, tests, changelog, git_ship and verify it lands
  status: pending
---

# Real model costs, no +?

Make the session cost line price every model the harness offers or routes to, with one pricing table in aura-model, a closest-family fallback for unknown ids, a one-time log of ids nothing matches, and tests.

## Todos

- [ ] Split pricing.rs into pricing/{mod,table,matching}.rs with the full multi-provider table and sources
- [ ] Closest-family fallback and one-time unknown-model log; wire into ModelCall and node turn price
- [ ] Coverage, per-component calculation and fallback tests; fix existing tests
- [ ] fmt, clippy, tests, changelog, git_ship and verify it lands

<!-- end of generated header: edit below -->

## Where things are

The cost line under the input is `SessionStats::cost_label` in `aura-ui-terminal/src/app/hud/mod.rs`; it appends `+?` (`format_partial_cost`) when a call was unpriced. A call is unpriced when `ModelCall::list_price` (`aura-gate-compare/src/tokens/mod.rs`) finds no price, and that goes to `aura_model::model_catalog::estimate_cost_usd` in `model_catalog/pricing.rs`. Its table only knows Anthropic and OpenAI models, so every router alias for Gemini, Grok, Kimi, DeepSeek, GLM, MiniMax, Qwen, gpt-oss, gpt-4.1/o3/o4-mini, the ChatGPT plan's Codex slugs and older Claude plan models show `+?`.

## Change

- Split `model_catalog/pricing.rs` into `pricing/mod.rs` (billing and estimate), `pricing/table.rs` (the one table, grouped by provider, with source and date) and `pricing/matching.rs` (lookup and family fallback).
- Each table row lists every name the model goes by (`gpt-oss-120b`, `oss-120b`) and its input, output, cache write and cache read price per million tokens. Prices for router models come from the providers' published rates as recorded in aura-gateway's billing rate cards; Anthropic and OpenAI rows keep their current values.
- Lookup order: exact name or dated snapshot, then the provider's live listing, then the closest relative: the name without variant words (`preview`, `latest`, `codex`...) and trailing date tags, then the nearest version of the same family and major version. Fireworks paths (`accounts/fireworks/models/kimi-k2p5`) are normalized first. `supersedes` keeps using exact prices only.
- `note_unpriced_model` logs a model id with no reasonable match once per process (tracing warn); `ModelCall::list_price` and the node's turn price call it.

## Tests

- Every model in the selector catalog, every aura-gateway alias, and known Claude plan and Codex ids has a price.
- One calculation test per price component (input, output, cache write, cache read), plus OpenAI-shaped cache reads.
- Family fallback: dated, versioned, variant and Fireworks names; unknown families stay unpriced and are logged once.
