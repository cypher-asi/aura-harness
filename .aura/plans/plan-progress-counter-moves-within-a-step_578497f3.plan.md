---
name: Plan progress counter moves within a step
overview: 'The plan''s step count gets a live share of the step under way, worked out on the hub from sub-work that already streams there: the member''s extra todo items and the `task` calls it hands out. The desktop app and the terminal UI both show it as `8/12 · 50%`.'
created_at: 2026-12-06T02:34:32Z
author: 8fbb65d1ec6bfafece562bf25a9b1fa96042cfa335591cd384ee1425fc274dc1
model: claude/claude-opus-5-5
machine: aura-rus548-8fbb
todos:
- id: ui-type
  content: Add StepShare, PlanView/MemberFactoryView.step and progress_label in aura-ui; fix literals
  status: pending
- id: tracker
  content: Write factory/step_work tracker with invariants doc and unit tests
  status: pending
- id: wire-cloud
  content: 'Wire cloud signals: plan_row todos_updated/tracked_view/sub_work_moved, turn_marks see'
  status: pending
- id: wire-local
  content: 'Wire local signals: agent_events/step_share.rs, sink hooks, plan_mode with_stage, member_stages'
  status: pending
- id: draw
  content: Draw the label in plan bar, TASKS header and SWARM row; terminal tests
  status: pending
- id: desktop
  content: Desktop plan bar test for the share and fixture fixes
  status: pending
- id: ship
  content: fmt, clippy, tests, file size check, changelog.d entry, git_ship
  status: pending
---

# Plan progress counter moves within a step

The plan's step count gets a live share of the step under way, worked out on the hub from sub-work that already streams there: the member's extra todo items and the `task` calls it hands out. The desktop app and the terminal UI both show it as `8/12 · 50%`.

## Todos

- [ ] Add StepShare, PlanView/MemberFactoryView.step and progress_label in aura-ui; fix literals
- [ ] Write factory/step_work tracker with invariants doc and unit tests
- [ ] Wire cloud signals: plan_row todos_updated/tracked_view/sub_work_moved, turn_marks see
- [ ] Wire local signals: agent_events/step_share.rs, sink hooks, plan_mode with_stage, member_stages
- [ ] Draw the label in plan bar, TASKS header and SWARM row; terminal tests
- [ ] Desktop plan bar test for the share and fixture fixes
- [ ] fmt, clippy, tests, file size check, changelog.d entry, git_ship

<!-- end of generated header: edit below -->

## How it works today

A member's plan row (`PlanView`) counts closed steps out of all steps (`PlanView::progress`). Four places draw that count: the plan bar over the to-do drawer (`renderer/plan_bar`), the TASKS panel's plan header (`renderer/tasks/mod.rs` `plan_item`), the SWARM members tree (`renderer/swarm/node.rs` `doing`, fed by `MemberFactoryView.progress` or the live todo count), and the plan dialog's status fact. The desktop app draws the terminal UI's own renderers, so a change there shows up in both front ends.

The count only moves when a plan step's status changes. For a cloud member, the hub's `PlanProgress` (`factory/plan_row.rs`) follows the streamed todo list but ignores items that are not plan steps (`PlanFile::follow_todos`). Nothing at all watches the `task` calls a member hands to helpers. That is why step 9 sat still for an hour while helpers kept finishing.

Signals the harness already has, so this change adds no new event:
- The member's todo list, streamed live. A cloud member's arrives as `RemoteEvent::Todos` (`cloud/turn_marks.rs` `follows_todos`). A local member's arrives as `todos_updated` in `agent_events/sink.rs`, which also writes extra items into the plan file as steps (`sync_todo_list`).
- The member's tool calls, streamed live. On the cloud side these are `RemoteEvent::ToolStart`, `ToolInput` and `ToolResult`, all of which pass through `TurnMark::see`. On the local side they go through `on_tool_start`, `on_tool_input_snapshot`, `on_tool_result` and `on_tool_call_failed` in the sink.

## Display decision

The count keeps today's form, `closed/total`. While the step under way has finished sub-work, a percentage for **that step** follows it: `8/12 · 50%` means 8 steps are done and the ninth is half done. A step with no finished sub-work shows exactly what it shows today (`8/12`). One shared function, `aura_ui::events::progress_label` (also `PlanView::progress_label`), makes the text for the plan bar, the TASKS plan header and the SWARM row, so the desktop app and the terminal UI agree. The plan dialog reads the plan file and has no live view, so it keeps `building 8/12`. The chat's plan card shows the plan as it was written, not its progress, so it doesn't change. This choice goes in the module docs of `plans.rs`.

## The step share (aura-ui)

In `crates/ui/aura-ui/src/events/views/plans.rs`, add `StepShare { step: usize, percent: u8 }`. `step` is the 1-based position of the step under way and `percent` is always between 1 and 99. Then:
- Add `PlanView.step: Option<StepShare>`, with serde default and skip-if-none so old payloads still parse.
- Add `progress_label(closed, total, step)` and `PlanView::progress_label`.
- Add the same `step` field to `MemberFactoryView` in `agents.rs`.
- Fix every struct literal the compiler flags with `step: None`. There are about 17 `PlanView` sites and 5 `MemberFactoryView` sites, nearly all tests. Each fix is one line, kept small because other members edit nearby files.

## Hub tracker (aura-app)

The new module `factory/step_work/` (`mod.rs` plus `tests.rs`) holds `StepWork`, a `Mutex<HashMap<AgentId, MemberWork>>`. It sits on `Flows` as `step_work`, next to `progress`. Its docs record the invariants below.
- **Step under way:** the first plan step in progress, else the first step still open. It is read from the `PlanView` todos the row is built from, so local and cloud rows use the same rule.
- **Extra todo items** (`note_todos`): items on the member's list that match no plan step by id or content. If no item matches any step (a list with its own ids, which `follow_todos` maps by position), none count as extras. Each extra belongs to the step that was under way when it first appeared. Done means completed, and cancelled items don't count. Local plans already take in extras as steps, so local rows find none.
- **Helper calls** (`call_started`, `call_input`, `call_ended`): only `task` calls count. When a call ends, its latest input is checked. A call with a `todo_id` is dropped, because its todo already moves. A detached call is dropped too, because its result arrives before the work is done. A failed call is dropped as well. A call that succeeds counts as done for the step under way when it ends. Calls still open count toward whichever step is under way now. `drop_open` clears open calls after a stream reset.
- **Share** (`share(agent, path, todos)`): done units divided by (all units + 1), rounded down to a percent. The extra 1 stands for the step's own wrap-up, so the share never reaches 100%; only the step's close moves the count to `9/12`. The highest percent shown for each step id is kept, and the share never drops below it. A share of 0% is `None`. A new plan path resets the member's work. The last result is kept for `last(agent)`, and `share` reports whether it changed.

## Wiring the signals (aura-app)

- In `factory/plan_row.rs`, `tracked_view` and `stage_moved` put the step onto the row. `todos_updated` first calls `note_todos`, then sends the row when a step changed or the share changed. A new `sub_work_moved(hub, agent)` re-sends the cloud row when the share changes: to the board, as `SetPlan`, and through `channels::send_channels` so the SWARM tab updates at once. `local_view` puts on the last share.
- In `cloud/turn_marks.rs`, `TurnMark::see` feeds `ToolStart`, `ToolInput` and `ToolResult` into `step_work`, and calls `sub_work_moved` when a counted call ends.
- The new file `agent_events/step_share.rs` holds an `impl UiCommandSink` block with the same calls for local members. It re-reads the plan under build (`plan_view`), puts on the stage and step, then shows it on the board, sends `SetPlan` and calls `send_channels`. `sink.rs` (474 lines) gets only one-line hooks in the tool handlers and the stream reset, plus the step in `sync_plan`.
- `plan_mode/mod.rs` `with_stage` adds `last(agent)`, so switching to the agent shows the share it already had.
- `channels/member_stages.rs` fills `MemberFactoryView.step` from `last(agent)`.

## Drawing it (aura-ui-terminal, desktop)

- `renderer/plan_bar/mod.rs` uses `plan.progress_label()` in both `row_count` and `plan_lines`.
- `renderer/tasks/mod.rs` `plan_item` uses the label while the plan is open and keeps `✓ n/n` once it is done.
- `app/swarm/tree.rs` gives `SwarmNode` a `step` field. When the factory view has both a step and progress, `node_of` takes the plan's progress from it; otherwise it falls back to live todos, as today. `renderer/swarm/node.rs` `doing` uses the label.

## Tests

- In aura-ui, unit tests check the label with and without a step.
- In `step_work/tests.rs`: sub-progress inside a step from extras and from helper calls; a new call never lowers the share; finished sub-work stays under 100%; a step completing moves the count and resets the share; a step with no sub-work gives `None`; `todo_id`, detached and failed calls are not counted; a new path resets; a list with its own ids has no extras.
- In `plan_row/tests.rs`, a cloud row built while sub-work finishes carries the share.
- On the terminal side: `renderer/plan_bar/tests/step.rs` checks that the bar draws `1/3 · 50%`, and that it draws `1/3` with no share. `app/swarm/tree/tests.rs` checks a SWARM row with a share.
- On the desktop side, `shell/pointer/tests/plan_bar_step.rs` paints the plan bar with a share and finds `1/3 · 50%` in the grid.

## Checks and shipping

From `repos/aura-harness`, run `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui -p aura-app -p aura-ui-terminal -p aura-desktop`, and `bash scripts/check_file_size.sh`. Then write `changelog.d/<branch>.md` and call `git_ship`.

## What could go wrong

- The cloud `ToolInput` may never arrive for a call. Such a call is then treated as a plain `task` and counted, which is the safe default.
- Calls cut off when a turn ends stay open and hold the share down, but the share never goes backwards.
- Calling `send_channels` once per finished sub-work unit reads the channel store. That happens minutes apart, so it is cheap enough.
