---
name: Show a busy agent's plan when it is opened
overview: When the user opens a local agent mid-turn, send the plan its turn is working on so the PLAN button and plan bar show at once, instead of clearing them until the plan next changes. Cloud agents already get theirs from the machine on every switch; that path stays as it is.
created_at: 2026-12-04T06:53:19Z
author: c19933fe0a7497a00f2d87ef443655ce6c494d934a3aa7895480c44041099ed4
model: claude/claude-opus-5-5
machine: aura-rus344-c199
todos:
- id: running-plan
  content: Add the plan field to Running plus set_turn_plan/turn_plan on AgentHub
  status: pending
- id: set-points
  content: Set the turn plan in start_work, run_agent_turn and UiCommandSink::plan_written
  status: pending
- id: switch-send
  content: Fall back to the turn plan in SidePanels::send_plans (staged); clear immediately only for cloud turns
  status: pending
- id: tests
  content: Add the busy-switch test and the plan_written test in tests/open_plan.rs
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, aura-app tests and the file-size check
  status: pending
- id: ship
  content: Write the changelog entry and git_ship
  status: pending
---

# Show a busy agent's plan when it is opened

When the user opens a local agent mid-turn, send the plan its turn is working on so the PLAN button and plan bar show at once, instead of clearing them until the plan next changes. Cloud agents already get theirs from the machine on every switch; that path stays as it is.

## Todos

- [ ] Add the plan field to Running plus set_turn_plan/turn_plan on AgentHub
- [ ] Set the turn plan in start_work, run_agent_turn and UiCommandSink::plan_written
- [ ] Fall back to the turn plan in SidePanels::send_plans (staged); clear immediately only for cloud turns
- [ ] Add the busy-switch test and the plan_written test in tests/open_plan.rs
- [ ] Run fmt, clippy -D warnings, aura-app tests and the file-size check
- [ ] Write the changelog entry and git_ship

<!-- end of generated header: edit below -->

## How it works today

Opening an agent runs `activate_agent` and then `show_active_agent` in `crates/surface/aura-app/src/event_loop/agents/activate.rs`. For a busy agent (a local or cloud turn running), that function sends `UiCommand::SetPlan(None)`. The comment says "Its turn shows its plan again when it next changes". The side-panel job (`side_panels.rs`, `SidePanels::send_plans`) only works out a plan strip from an **idle** session's `active_plan`. A running local agent's session lives inside its turn task, so nothing sends its plan. The UI (`aura-ui-terminal`, which the desktop shares) drops `SetPlan` for agents that are off screen (`agent_views/offscreen.rs`). So the plan the turn sent before the switch is lost, and the PLAN button and plan bar stay empty until the next `create_plan` or todo sync.

Cloud agents work differently. `fill_side_panels` builds `MachinePlans`, and `MachinePlans::send` always sends `SetPlan(strip)` from the machine's plans and the copied record, whether or not a turn is running. That comes after the immediate `SetPlan(None)`, so cloud agents already show their plan when opened. I'm leaving that path alone and keeping the immediate clear for running cloud agents only, so a slow machine read doesn't show the previous agent's plan in the meantime.

## The change: keep the turn's plan on its running entry

The hub already keeps one `Running` entry per agent with work in flight (`subagents/mod.rs`, managed in `subagents/running.rs`). The entry holds the turn's kernel, so its workspace is known. Add the plan the turn is working on to that entry:

- In `subagents/mod.rs`, give `Running` a field `plan: Option<String>` (the workspace-relative plan path) with a one-line doc. The file is at 494 lines. If the field pushes it past 500, move the `Running` struct into `running.rs`.
- In `subagents/running.rs`, have `start_running` start it as `None`. Add `set_turn_plan(&self, agent_id, plan: Option<String>)`, which updates the entry if there is one and does nothing otherwise. Add `turn_plan(&self, agent_id) -> Option<(PathBuf, Option<String>)>`, which returns the running kernel's `agent_workspace()` and the plan, or `None` when the agent isn't running.
- In `start_work.rs`, right after `state.hub.start_running(...)`, call `state.hub.set_turn_plan(agent_id, session.active_plan.clone())`. This runs on the event loop before the turn task is spawned, so opening the agent straight after the turn starts already sees the plan. There is no race with the turn task.
- In `handlers/mod.rs`, at the start of `run_agent_turn`, set it again from `session.active_plan` through `session.hub.hub()`. This covers spawns (`subagents/task_turn.rs`) and `/compare` arms, and resets the plan between the runs of one turn, after `turns::keep` has updated `active_plan`.
- In `agent_events/sink.rs`, `UiCommandSink::plan_written`, after `self.state.plan_path` is set, call `set_turn_plan(self.plan.agent, Some(path))` through `self.plan.hub.hub()`. A plan written mid-turn then becomes the one an opened agent shows. `sync_plan` doesn't change the path, and its todo changes are on disk, which the switch reads.

The entry is removed when the turn's work stops (`stop_running` / `stop_running_if`), so nothing goes stale. Once the turn ends, the idle session's `active_plan` takes over as before.

## Sending it on a switch

- In `side_panels.rs`, `SidePanels::send_plans`: when `self.strip` is `None` (no idle session) and the agent isn't a cloud one, which already returned early, fall back to `self.hub.turn_plan(self.agent_id)`. It is read inside the job right before the blocking read, so it is as fresh as possible. A running agent with no plan then gets `SetPlan(None)`, the same as today. Update the `strip` field's doc to say so.
- Pass the strip view through `factory::plan_row::with_stage(Some(&self.hub.factory_flows), agent, view)`. A factory member's plan row then keeps its stage, the same way the live turn's view (`UiCommandSink::staged`) and `send_plan_of` do.
- In `activate.rs`, `show_active_agent`: send the immediate `SetPlan(None)` only when `state.cloud.is_running(agent_id)`, and reword the comment. A local busy agent now gets its plan from the side-panel job like an idle agent, without a flash of "no plan" first. Remove the `running` local if nothing else uses it.

The PLAN button's look and placement aren't touched. It reads the same `account.active_plan` that `SetPlan` sets. RUS332's branch `aura/plan-button-and-agent-header-2-rus332` is still only on origin and not merged, so I'll build on main. The change is event-loop only, so it shouldn't conflict with that UI branch. If it lands first, `git_ship` merges main in.

## Tests

Both tests go in `crates/surface/aura-app/src/event_loop/tests/open_plan.rs`, which already has `give_plan` and `PLAN` (196 lines, so there is room):

- **`opening_a_busy_agent_shows_its_plan_at_once`.** Give the first agent the plan with `give_plan(.., "pending")`. Start a held turn with `message(first, "slow job", true)` and assert `is_running(first)`. Select the second agent, then the first again. Call `settle` and `drain`, then assert that the last `SetPlan` addressed to the first agent is `Some(view)` with `view.name == "Parser"`. Release with `fixture.gate.add_permits(1)`. Without the fix the last `SetPlan` is `None`, so the test fails.
- **`a_plan_written_mid_turn_is_the_turns_plan`.** Call `hub.start_running(first, kernel, ..)`, then run `forward_agent_events` with a `TurnPlan` whose `HubLink` points at `fixture.hub` (as in `tests/plan_fallback.rs`). Feed it a successful `create_plan` tool-result event whose output carries the saved-plan line for a plan file written into the workspace. Assert that `hub.turn_plan(first)` names that path.

## Checks and shipping

- Run from `repos/aura-harness`: `cargo fmt`, `cargo clippy -p aura-app --all-targets -- -D warnings`, `cargo test -p aura-app open_plan`, then `cargo test -p aura-app` in full, and `bash scripts/check_file_size.sh`.
- Add the changelog entry `repos/aura-harness/changelog.d/show-current-plan-when-opening-an-agent-rus344.md` under "Fixed": opening an agent mid-turn shows its plan (PLAN button and plan bar) at once.
- Ship with `git_ship` and note anything odd from the merge queue in the report.
