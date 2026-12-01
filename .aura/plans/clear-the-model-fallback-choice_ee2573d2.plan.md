---
name: Clear the /model fallback choice
overview: Add `/model fallback default`, which drops an agent's saved plan-limit fallback choice from memory and from its registry row, so it follows `AURA_PLAN_LIMIT_FALLBACK` again, also after a restart.
created_at: 2026-11-30T23:44:50Z
author: 2c26888b4d13d2880b670b7702f73cdb2b4ae00a477346bc461632fcda83091e
model: claude/claude-opus-5-5
machine: aura-rus211-2c26
todos:
- id: branch
  content: git_start_task off latest main (clear model fallback choice)
  status: pending
- id: clear
  content: PlanFallbacks::clear and AgentHub::follow_default_plan_fallback; module docs
  status: pending
- id: command
  content: Handle `/model fallback default` and reword the no-arg status in models.rs; UI doc comments
  status: pending
- id: tests
  content: Unit clear test, app restart test (verify it fails without the write), terminal parse test
  status: pending
- id: docs
  content: Update configuration.md and add a changelog.d entry
  status: pending
- id: verify
  content: fmt, clippy -D warnings, tests, file-size check
  status: pending
- id: ship
  content: git_ship and confirm it landed on main
  status: pending
---

# Clear the /model fallback choice

Add `/model fallback default`, which drops an agent's saved plan-limit fallback choice from memory and from its registry row, so it follows `AURA_PLAN_LIMIT_FALLBACK` again, also after a restart.

## Todos

- [ ] git_start_task off latest main (clear model fallback choice)
- [ ] PlanFallbacks::clear and AgentHub::follow_default_plan_fallback; module docs
- [ ] Handle `/model fallback default` and reword the no-arg status in models.rs; UI doc comments
- [ ] Unit clear test, app restart test (verify it fails without the write), terminal parse test
- [ ] Update configuration.md and add a changelog.d entry
- [ ] fmt, clippy -D warnings, tests, file-size check
- [ ] git_ship and confirm it landed on main

<!-- end of generated header: edit below -->

## How it works today

PR #318 (q668, on main) saves each agent's `/model fallback zos|off` choice on its agent registry row (`AgentRecord.plan_limit_fallback`) and restores it into `PlanFallbacks` when the `AgentHub` is built. A saved choice always wins over `AURA_PLAN_LIMIT_FALLBACK`, and nothing can remove it. The registry already supports clearing: `AgentRegistry::set_plan_limit_fallback(agent, None)` drops the field, and a registry test covers a reload after clearing. What's missing is the in-memory side and a command.

The terminal already passes any word after `/model fallback` to the event loop as `UiEvent::SetPlanFallback(Some(word))` (`plan_fallback_arg` in `aura-ui-terminal/src/app/slash/account.rs`), so the UI crates need only doc-comment updates.

## The change

- In `crates/surface/aura-app/src/event_loop/subagents/plan_fallback.rs`, add `PlanFallbacks::clear(agent)`, which removes the agent from the `chosen` map. Add `AgentHub::follow_default_plan_fallback(agent) -> Result<(), AgentRegistryError>`. Like `choose_plan_fallback`, it clears memory first, then writes `None` to the registry under the registry lock. Update the module docs to say how a choice is cleared.
- In `crates/surface/aura-app/src/event_loop/handlers/models.rs`, `plan_fallback_reply` recognizes `default` (any case) before `PlanLimitFallback::parse`. I'm leaving `none` as it is, a synonym for `off`, so existing behavior doesn't change. `default` clears the choice and replies with a success line: "Plan-limit fallback: follows the default (AURA_PLAN_LIMIT_FALLBACK), now <zos|off>." If the registry write fails, the agent still follows the default for this session, and a warning says the choice comes back after a restart. Unknown words now get "Use zos, off or default."
- The no-argument reply already separates the two cases. I'm rewording it so the default case reads "this agent follows the default (AURA_PLAN_LIMIT_FALLBACK)", and the chosen case points to `/model fallback default` to go back. `plan_fallback_reply` is near the 50-line limit, so the status text and the clear path move into small helpers (`plan_fallback_status`, `follow_default_reply`).
- The doc comments on `UiEvent::SetPlanFallback` (`aura-ui/src/events/event.rs`) and `model_command` (`account.rs`) change to `zos|off|default`.

## Tests

- **Unit** (`plan_fallback.rs` tests): after `choose` then `clear`, `of` returns the default and `is_chosen` is false.
- **App** (`event_loop/tests/plan_fallback.rs`): `a_cleared_model_fallback_follows_the_default_after_a_restart` sets `zos` on the active agent, then sends `/model fallback default`. It checks that the agent now reads the fixture's default (`off`) and that a turn carries `off`. It then reopens `AgentRegistry` from the fixture's data dir and rebuilds `PlanFallbacks` with a `Zos` default through `saved` and `restore`. It asserts the agent gets `zos` from the default and `is_chosen` is false, which shows the cleared choice did not come back. It also checks that the no-argument reply says it follows the default. I'll confirm the test fails when the registry write is left out.
- **Terminal** (`aura-ui-terminal` `model_selector.rs`): `/model fallback default` sends `SetPlanFallback(Some("default"))`.

## Docs and checks

- In `docs/configuration.md`, the Plan-limit fallback section adds `/model fallback default`: it drops the agent's choice, so the agent follows the variable again, after restarts too.
- New changelog entry: `repos/aura-harness/changelog.d/<branch-suffix>.md`.
- Run from `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy -p aura-app -p aura-ui -p aura-ui-terminal --all-targets -- -D warnings`, `cargo test -p aura-app`, `cargo test -p aura-ui-terminal model_fallback`, and `bash scripts/check_file_size.sh`. Then `git_ship` and confirm the merge reached origin/main.
