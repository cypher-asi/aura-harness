---
name: ChatGPT picker misses GPT-6.3 Astra
overview: The ChatGPT plan list is already fetched live from Codex, but Aura asks as Codex 0.172.0 and the backend hides models that need a newer Codex; GPT-6.3 Astra needs 0.177.0. Identify as the current Codex, let a newer version be set without a rebuild, and bring the built-in fallback, prices and docs up to 6.3.
created_at: 2026-12-13T00:09:52Z
author: 62095ebd4a01eb41b8400236e1b4deafe900d1f68a3f2a9d2e226a83437d911a
model: claude/claude-opus-5-5
machine: aura-rus897-6209
todos:
- id: version
  content: Bump CODEX_CLIENT_VERSION to 0.177.4 and add AURA_CODEX_CLIENT_VERSION override (newer-of) with tests
  status: pending
- id: ua
  content: 'aura-auth-chatgpt: user agent from the effective version; update tests'
  status: pending
- id: catalog
  content: Fallback list, price row, tier/alias tests for GPT-6.3 Astra; list request uses effective version
  status: pending
- id: docs
  content: docs/cli.md and changelog entry
  status: pending
- id: verify
  content: fmt, clippy, tests for touched crates; live 6.3 Astra turn; ship
  status: pending
---

# ChatGPT picker misses GPT-6.3 Astra

The ChatGPT plan list is already fetched live from Codex, but Aura asks as Codex 0.172.0 and the backend hides models that need a newer Codex; GPT-6.3 Astra needs 0.177.0. Identify as the current Codex, let a newer version be set without a rebuild, and bring the built-in fallback, prices and docs up to 6.3.

## Todos

- [ ] Bump CODEX_CLIENT_VERSION to 0.177.4 and add AURA_CODEX_CLIENT_VERSION override (newer-of) with tests
- [ ] aura-auth-chatgpt: user agent from the effective version; update tests
- [ ] Fallback list, price row, tier/alias tests for GPT-6.3 Astra; list request uses effective version
- [ ] docs/cli.md and changelog entry
- [ ] fmt, clippy, tests for touched crates; live 6.3 Astra turn; ship

<!-- end of generated header: edit below -->

## Cause

The "ChatGPT plan (direct)" group is not hardcoded: `aura-model/src/plan_models/chatgpt.rs` fetches `GET chatgpt.com/backend-api/codex/models?client_version=0.172.0` and shows what it returns, in Codex's order. The Codex backend leaves out every model whose `minimal_client_version` is above the version the client claims.

Evidence:

- Codex's bundled catalog (`codex-rs/models-manager/models.json`) at `rust-v0.177.4`, the latest release (2026-12-12), lists `gpt-6.3-astra` ("GPT-6.3-Astra", priority 1, `minimal_client_version` 0.177.0, context 272k default / 872k max). At `rust-v0.172.0` it is absent. There is no 6.3 Sol, Terra or Luna: Astra is the only 6.3 model.
- 6.3 Astra's `available_in_plans` is identical to 6.2 Astra's, which the user does see, so the plan is not the cause.
- `list_models` on this node shows exactly the user's list (6.2 Sol … 5.6 Luna) with no 6.3.
- A one-word turn on `chatgpt/gpt-6.3-astra` over the user's linked ChatGPT plan already answers today (a bogus slug is refused by ChatGPT with "model is not supported"), so the account is offered 6.3 Astra; only the list hides it.

## Fix

- Bump `aura_core_auth::CODEX_CLIENT_VERSION` to `0.177.4`, the version both the model list and turn requests (`User-Agent: codex_cli_rs/…`) identify as. 6.3 Astra's Codex entry differs from 6.2 Astra's only in description, audio input and the minimum version, so turns need no protocol change.
- Add `AURA_CODEX_CLIENT_VERSION`: a newer Codex release to identify as, read once. The effective version is the newer of it and the built-in one, so a stale setting can never hide models a later Aura knows. Invalid values are ignored. This makes the next model gated on a newer Codex appear without a code change.
- `aura-auth-chatgpt`: replace the `USER_AGENT` constant with a function built from the effective version.
- Built-in fallback list (`model_catalog/selector.rs`, used only until the plan's list first loads and nothing is cached): GPT-6.3 Astra replaces GPT-6.2 Astra as the frontier entry. The cached `AURA_HOME/chatgpt_models.json` stays the fallback once a list has loaded.
- Price table: `gpt-6-3-astra` at $8 / $40 / $10 / $0.40 per million (OpenAI's list price, as OpenRouter publishes it). At the same price as 6.2 Astra, Gate's `supersedes` moves frontier work to 6.3 Astra.
- Docs (`docs/cli.md`) and a changelog entry.

## Tests

- `aura-core-auth`: the version picker takes the newer of built-in and override, ignores invalid and older values.
- `aura-auth-chatgpt`: the user agent names the effective version.
- `aura-model`: a 6.3 Astra Codex entry lists with its label and context window; tier Frontier; priced exactly; built-in fallback lists 6.3 Astra.
- `aura-app`: with the 0.177 list, `/model chatgpt`, `astra` pick GPT-6.3 Astra; `astra 6.2` still picks 6.2.

## Decisions

- Identify as Codex 0.177.4 (latest release) rather than 0.177.0 (the minimum 6.3 needs), matching what real Codex users send.
- No automatic tracking of the newest Codex release (e.g. from npm): claiming a version Aura was never checked against could make the backend serve models needing client features Aura lacks. The env override is the no-rebuild path, opt-in.
- Don't add 6.3 models other than Astra: Codex offers none.
- Live verification runs on this cloud node with the user's linked ChatGPT plan via the harness (`task` with `model: chatgpt/gpt-6.3-astra`), read-only; the picker will list 6.3 here once a build with the fix runs on the node.
