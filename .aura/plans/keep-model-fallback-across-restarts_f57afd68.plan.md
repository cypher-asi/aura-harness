---
name: Keep /model fallback across restarts
overview: Save each agent's `/model fallback` choice on its row in the agent registry (the RocksDB `agents` family, where titles, folders and codes already live) and load it back into the hub at startup, so `zos` and `off` both survive a restart while `AURA_PLAN_LIMIT_FALLBACK` stays the default for agents that never chose.
created_at: 2026-11-30T20:01:21Z
author: 2c26888b4d13d2880b670b7702f73cdb2b4ae00a477346bc461632fcda83091e
model: claude/claude-opus-5-5
machine: aura-rus211-2c26
todos:
- id: branch
  content: git_start_task off latest main (keep-model-fallback-across-restarts)
  status: pending
- id: store-field
  content: Add plan_limit_fallback to AgentRecord and fix its struct literals (store-db, app, shadow test fixtures)
  status: pending
- id: registry
  content: Add field, accessor and set_plan_limit_fallback to the registry; map it in persist.rs
  status: pending
- id: app-wire
  content: PlanFallbacks::saved/restore, restore in AgentHub::new, choose_plan_fallback write-through in /model fallback
  status: pending
- id: tests
  content: Registry reopen test, store-db old-row test, PlanFallbacks unit test, app survives-a-restart test
  status: pending
- id: docs
  content: Update configuration.md, module docs and changelog.d entry
  status: pending
- id: verify
  content: fmt, clippy -D warnings, crate tests, file-size check
  status: pending
- id: ship
  content: git_ship and confirm the PR landed in the queue
  status: pending
---

# Keep /model fallback across restarts

Save each agent's `/model fallback` choice on its row in the agent registry (the RocksDB `agents` family, where titles, folders and codes already live) and load it back into the hub at startup, so `zos` and `off` both survive a restart while `AURA_PLAN_LIMIT_FALLBACK` stays the default for agents that never chose.

## Todos

- [ ] git_start_task off latest main (keep-model-fallback-across-restarts)
- [ ] Add plan_limit_fallback to AgentRecord and fix its struct literals (store-db, app, shadow test fixtures)
- [ ] Add field, accessor and set_plan_limit_fallback to the registry; map it in persist.rs
- [ ] PlanFallbacks::saved/restore, restore in AgentHub::new, choose_plan_fallback write-through in /model fallback
- [ ] Registry reopen test, store-db old-row test, PlanFallbacks unit test, app survives-a-restart test
- [ ] Update configuration.md, module docs and changelog.d entry
- [ ] fmt, clippy -D warnings, crate tests, file-size check
- [ ] git_ship and confirm the PR landed in the queue

<!-- end of generated header: edit below -->

## How it works today

`PlanFallbacks` in `crates/surface/aura-app/src/event_loop/subagents/plan_fallback.rs` holds a default (read from `AURA_PLAN_LIMIT_FALLBACK` by `PlanLimitFallback::from_env`) and an in-memory map of per-agent choices. `/model fallback zos|off` calls `PlanFallbacks::choose` from `plan_fallback_reply` in `event_loop/handlers/models.rs`. Local turns (`setup.rs` line 339) and cloud turns (`setup.rs` line 388) read `PlanFallbacks::of`. Nothing writes the map to disk, so it is empty after a restart.

The only place the app keeps per-agent settings across restarts is the agent registry (`aura-engine-registry`): each agent is one `AgentRecord` row in the `agents` column family of the agent-state RocksDB, mirroring `RegisteredAgent` (title, folder, code, subtitle). Per-agent mode and approval are memory-only, and `tui.json` is app-wide, so the registry row is where the choice belongs.

## Where the choice is stored

- `AgentRecord` in `crates/store/aura-store-db/src/agents/records.rs` gets `plan_limit_fallback: Option<String>` with `#[serde(default, skip_serializing_if = "Option::is_none")]`. Rows written before load as `None`, and rows without a choice serialize exactly as today.
- `RegisteredAgent` in `crates/engine/aura-engine-registry/src/registry/mod.rs` gets the same private field. A typed accessor `plan_limit_fallback(&self) -> Option<PlanLimitFallback>` parses it with `PlanLimitFallback::parse` (the registry already depends on `aura-model`). An unreadable word reads as `None`, so the agent follows the default.
- `persist.rs` maps the field in `agent_row`, `agent_of` and `row_matches`, so a change to the choice alone is written. The other `RegisteredAgent` literals (`create.rs`, `load.rs`, `placement.rs`, tests) get `plan_limit_fallback: None`.
- `AgentRegistry::set_plan_limit_fallback(agent_id, Option<PlanLimitFallback>)` goes in `registry/edit.rs`, next to `set_title`. It stores `as_str()` (`"zos"` or `"off"`) and persists. An unknown agent returns `NoSuchAgent`.

The Postgres shadow copies `agents` rows as their JSON, so the new field goes along with no Postgres code change. Adding a field does break the `AgentRecord { .. }` struct literals in test fixtures. Each of those gets one `plan_limit_fallback: None,` line: two in `aura-store-db` tests, one each in `aura-app` `local_store/tests/support.rs` and `session/opening/tests.rs`, and four in `aura-store-shadow` (`src/domains/registry.rs` tests, `src/domains/channels/tests.rs`, `tests/it/channels.rs`, `tests/it/domains.rs`). Those are compile-only fixture edits, with no Postgres logic and no new store. The report will say so for the agent that owns Postgres.

## How the app saves and restores it

- `PlanFallbacks` gains `saved(registry: &AgentRegistry) -> Vec<(AgentId, PlanLimitFallback)>`, which lists the registry's agents that have a choice, and `restore(choices)`, which puts them in the map.
- `AgentHub::new` in `subagents/setup.rs` calls `PlanFallbacks::saved(&parts.registry)` before the registry moves into the hub, then `hub.status.plan_fallbacks.restore(saved)` once the hub is built. `assemble` stays as it is, at the 50-line limit.
- A new `AgentHub::choose_plan_fallback(agent, fallback) -> Result<(), AgentRegistryError>` in `plan_fallback.rs` sets the in-memory choice first, then writes it to the registry under `lock(&self.registry)`.
- `plan_fallback_reply` calls it. If the save fails, the choice still applies for this session, and the reply is a warning that it could not be saved and lasts until the app restarts.
- The module docs of `plan_fallback.rs` and the reply wording no longer say the choice lasts "until the app restarts".

## How the choice and the env setting combine

A saved choice always wins, for both `zos` and `off`. `AURA_PLAN_LIMIT_FALLBACK`, read at startup as today, applies only to agents that never ran `/model fallback`. So with `AURA_PLAN_LIMIT_FALLBACK=zos`, an agent that chose `off` stays off after a restart, and the others get zos. With the variable unset, an agent that chose `zos` keeps zos after a restart. Changing the variable later does not touch agents that chose. There is no way to clear a choice back to "follow the default"; that is left out to keep the scope tight, and the report notes it as a possible follow-up. Cloud turns already read `PlanFallbacks::of`, so restored choices reach cloud agents with no further change.

## Tests

- In `aura-engine-registry`, `registry/tests/plan_fallback.rs` (a module in `tests/mod.rs`) sets `zos` on one agent and `off` on another and reopens the registry from the same data dir. It checks that both come back, that a third agent reads `None`, that an unknown agent is an error, and that setting `None` clears the choice.
- In `aura-store-db`, a row whose JSON has no `plan_limit_fallback` key decodes as `None`, so older databases still load.
- In the unit tests of `plan_fallback.rs`, restored choices win over a `Zos` default: `off` stays off, and an agent with no choice follows the default.
- In `aura-app` `event_loop/tests/plan_fallback.rs`, the test `a_model_fallback_choice_survives_a_restart` runs `/model fallback zos` on the active agent through `handle_ui_event`. It then sets `state.active` to the second agent and runs `/model fallback off`. It reopens `AgentRegistry::load_or_init_in` on the fixture's data dir and rebuilds `PlanFallbacks` with a `Zos` default through `saved` and `restore`, the same calls `AgentHub::new` makes. It asserts zos for the first agent, off for the second (even though the default is zos), and the default for an agent that never chose.

## Docs, changelog, checks

- In `docs/configuration.md`, the Plan-limit fallback section changes "A `/model fallback` choice lasts until the app restarts" to say the choice is kept with the agent and wins over the variable.
- The changelog entry goes in a new file, `repos/aura-harness/changelog.d/<branch-suffix>.md`.
- Run from `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-store-db`, `cargo test -p aura-engine-registry`, `cargo test -p aura-store-shadow`, `cargo test -p aura-app plan_fallback`, and `bash scripts/check_file_size.sh`.
- Then `git_ship` and confirm the PR landed.
