---
name: 'Members keep going: lift the cloud turn cap, compact instead of stopping'
overview: RUS531's "budget" was the agent loop's 300-model-call iteration cap, which only cloud members still have, and its 60% warning tells the model to "wrap up immediately ... and stop". Give cloud members the same uncapped turns local members get, stop telling any agent to stop, tell members that context is compacted, and test a member turn that crosses the compaction trigger and carries on.
created_at: 2026-12-06T03:23:15Z
author: 58c8841c7f2815203867d0c35326f2cd0defcb8df7b37e290728eff04ada0c1c
model: claude/claude-opus-5-5
machine: aura-rus562-58c8
todos:
- id: start
  content: git_start_task for the fix branch
  status: pending
- id: cloud-uncapped
  content: Hub chat_request sends max_turns u32::MAX; node lifts per-task caps when max_turns is u32::MAX; tests in wire.rs and state/tests.rs
  status: pending
- id: warnings
  content: Reword budget.rs warnings (name the iteration limit, no 'stop'), update module docs, add table test
  status: pending
- id: member-prompt
  content: Add MEMBER_KEEP_GOING line to render_member and assert it in channels/tests/create.rs
  status: pending
- id: loop-tests
  content: 'Add agent_loop/tests/long_turn.rs: compaction past trigger carries on; 320 calls without budget notices'
  status: pending
- id: docs
  content: Record findings in module docs, docs/agents.md and a changelog.d entry
  status: pending
- id: gates-ship
  content: Run fmt, clippy, tests for the four crates and file-size check; git_ship and see it into main
  status: pending
---

# Members keep going: lift the cloud turn cap, compact instead of stopping

RUS531's "budget" was the agent loop's 300-model-call iteration cap, which only cloud members still have, and its 60% warning tells the model to "wrap up immediately ... and stop". Give cloud members the same uncapped turns local members get, stop telling any agent to stop, tell members that context is compacted, and test a member turn that crosses the compaction trigger and carries on.

## Todos

- [ ] git_start_task for the fix branch
- [ ] Hub chat_request sends max_turns u32::MAX; node lifts per-task caps when max_turns is u32::MAX; tests in wire.rs and state/tests.rs
- [ ] Reword budget.rs warnings (name the iteration limit, no 'stop'), update module docs, add table test
- [ ] Add MEMBER_KEEP_GOING line to render_member and assert it in channels/tests/create.rs
- [ ] Add agent_loop/tests/long_turn.rs: compaction past trigger carries on; 320 calls without budget notices
- [ ] Record findings in module docs, docs/agents.md and a changelog.d entry
- [ ] Run fmt, clippy, tests for the four crates and file-size check; git_ship and see it into main

<!-- end of generated header: edit below -->

## What the budget actually was

It was not context and not money. It was the agent loop's **iteration cap**: at most `aura_core_types::MAX_TURNS` (300) model calls per turn.

- A member that runs on the hub's own computer gets `LongRunSettings::apply` (`crates/surface/aura-app/src/long_run.rs`), which sets `max_iterations`, `max_turns_per_task` and `max_iterations_per_task` to unlimited. For it, the cap and its warnings never fire.
- A cloud member (like RUS531, and every member of #aura) runs its turn on its machine's node. The hub's `chat_request` (`crates/engine/aura-engine-cloud/src/hub/request.rs`) leaves `ModelSelection::max_turns` unset, so the node's `Session` keeps `max_turns = 300` and `agent_loop_config()` (`crates/surface/aura-node/src/gateway/session/state/mod.rs`) builds a capped loop.
- In a capped loop, `check_budget_warnings` (`crates/agent/aura-agent/src/agent_loop/context.rs`) puts `budget::check_budget_warning`'s text into the conversation. At call 90 it says "You have used 30% of your iteration budget". At call 180 it says "WARNING: You have used over 60% of your iteration budget. Wrap up immediately. Complete your current changes and stop." At call 300 the loop stops with `budget_stop`. A multi-batch task passes 180 calls easily. RUS531's "my budget is almost gone, so I'm stopping here" is the model following that 60% notice.

Context compression was never the problem. The node's loop already compacts at 70% of the model's window (`compaction_trigger` from `aura_config::COMPACTION_TRIGGER_DEFAULT`, run by `compact_if_needed` before every model call, with summary escalation in `aura-context-compaction`). Nothing told RUS531 its context was low; the harness told it its iteration budget was. Claude models can also track their own token use and stop early, so the member prompt will say plainly that context is compacted.

No spend cap was involved. The only per-turn spend limit is `AURA_TUI_MAX_TURN_COST_USD` (off by default), and its stop message already names it. It stays as it is.

## The fix

- **Cloud turns run uncapped, like local ones.** `chat_request` sets `max_turns: Some(u32::MAX)`, the existing wire sentinel for no limit. In `Session::agent_loop_config`, when `max_turns == u32::MAX`, also set `max_turns_per_task` and `max_iterations_per_task` to `u32::MAX`, as `LongRunSettings::apply` does. Otherwise the per-task cap would still stop a member at 300 calls. Other node clients that don't send `max_turns` keep the 300 default.
- **No harness notice tells an agent to stop.** Agents that keep a real cap, such as `task` subagents with a `SubagentBudget`, still get warnings, but reworded in `crates/agent/aura-agent/src/budget.rs`:
  - Each one names the limit as this turn's iteration limit, a cap on model calls, and says it is not context, which is compacted automatically.
  - The 60% notice asks the agent to finish the change in progress before starting anything new, and drops "wrap up immediately ... and stop".
  - The 40% no-write notice says "move from exploring to implementing" instead of "Stop exploring".
  - Thresholds, decision names (`iteration_budget_warning`) and the hard stop at the cap are unchanged.
- **Members are told to keep going.** A new `MEMBER_KEEP_GOING` line goes in the member `<channel>` block (`render_member` in `crates/surface/aura-app/src/event_loop/channels/prompt.rs`): context is compacted automatically as it fills and turns have no step limit, so carry a long or multi-part task through in this turn, and never stop or hand work back because context, tokens or budget seem low. The line never changes, so the cached system prompt stays stable. Cloud members get it through `cloud_turn`'s channel block.

## Tests

- **Agent loop, in a new `crates/agent/aura-agent/src/agent_loop/tests/long_turn.rs`** (add `mod long_turn;` to `tests/mod.rs`). The config is the one a cloud member's node builds: unlimited iterations, `max_context_tokens` 200k and the default trigger. A test provider answers auxiliary (summary) requests with a summary. Otherwise it returns `run_command` tool calls with distinct inputs, then `EndTurn` with "Done". Its usage reports roughly the request's size.
  - `a_member_turn_compacts_past_the_trigger_and_carries_on`: tool results of about 24k characters push the context past 70% partway through about 40 steps. The test asserts that a `DecisionSource::Compaction` decision was emitted, that the next request is smaller than the peak, that every scripted step ran and the turn ended with "Done", that `budget_exhausted` is false, and that no warning event mentions a budget or an iteration limit.
  - `a_member_turn_runs_past_300_calls_without_budget_notices`: 320 small steps all run, with no budget warning and no `budget_stop` decision. This is RUS531's case.
- **Budget texts**, in `budget.rs`: a table test checks that no warning contains "stop" and that each names the iteration limit. The existing 30/40/60% tests and `event_sequence_tests`' "30%" check still pass.
- **Node**, in `crates/surface/aura-node/src/gateway/session/state/tests.rs`: a session with `max_turns = u32::MAX` builds a config with unlimited `max_iterations`, `max_turns_per_task` and `max_iterations_per_task`. A default session keeps 300.
- **Hub**, in `crates/engine/aura-engine-cloud/src/hub/tests/wire.rs`: `chat_request` asks for `max_turns: Some(u32::MAX)`.
- **Member prompt**, in `channels/tests/create.rs`: `channel_prompt_tells_a_member_how_members_work_together` also checks the keep-going line.

## Docs and shipping

- The findings go in module docs: what the budget was and why it differed for cloud members (`budget.rs` `//!`), and why the hub sends `u32::MAX` (`request.rs` and the node's `max_turns` field doc). The `MEMBER_KEEP_GOING` doc says why the line exists.
- `docs/agents.md` gets a short "Long tasks" section: compaction instead of budget stops, no step limit for members, the cost cap left as is.
- The changelog entry is a new file in `repos/aura-harness/changelog.d/` named after the branch.
- Gates, run from `repos/aura-harness`: `cargo fmt --all -- --check`; `cargo clippy` on `aura-agent`, `aura-node`, `aura-engine-cloud` and `aura-app` with `--all-targets -D warnings`; `cargo test` for those four crates (focused on the touched modules first); and `bash scripts/check_file_size.sh`. Then `git_ship`, and fix on the branch until it is in main.

## Risks

- Uncapped cloud turns could run away. The same holds for local members today, and the bounds that remain are the hub's 6-hour `TURN_TIMEOUT`, stall and no-progress guards, cancellation, and the optional cost cap.
- Wording changes in warnings could break string assertions elsewhere. The search found only "30%", "40%" and "60%" checks, which stay.
