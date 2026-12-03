---
name: Plan row progress for factory members
overview: Make a channel member's plan row count finished steps and name the factory stage (planning, building, shipping) live, local or cloud, reaching N/N, by tracking the plan the factory builds on the hub and feeding it the member's todo lists, which cloud turns currently drop.
created_at: 2026-12-03T05:15:09Z
author: efda38521a13c46f859ffb2f6971d2b4180e82e8507c62a0f21d2be1a08963fc
model: claude/claude-opus-5-5
machine: aura-rus263-efda
todos:
- id: start
  content: git_start_task 'plan row progress'
  status: pending
- id: follow-todos
  content: Add PlanFile::follow_todos (id, content, position) with tests in aura-exec-tools
  status: pending
- id: wire
  content: Move map_outbound to hub/outbound.rs, map todos_updated to RemoteEvent::Todos, pass it in quiet follow, update wire test
  status: pending
- id: prompt
  content: Add build_plan_prompt_on_machine seeding the todo list, with tests
  status: pending
- id: turn-readers
  content: Add turn::written_plan and turn::todo_list (replay todo_write) with tests
  status: pending
- id: plan-row
  content: 'Create factory/plan_row.rs: PlanProgress in Flows, stage_label, with_stage, todos_updated, stage_moved'
  status: pending
- id: cloud-forward
  content: Split cloud/forward into a dir, handle RemoteEvent::Todos (SetTodos + plan row) via turn_marks
  status: pending
- id: hooks
  content: 'Wire after_cloud_turn/after_local_turn: follow final list, start tracking, seeded build prompt, stage_moved'
  status: pending
- id: machine-overlay
  content: Overlay tracked progress and staged strip in MachinePlans::send, adopt after restart
  status: pending
- id: local-stage
  content: Keep the stage on SetPlan from sink plan_written/sync_plan
  status: pending
- id: channel-tasks
  content: channel_tasks member plan/progress from tracked plan
  status: pending
- id: walk-test
  content: Write tests/plan_row.rs walking 0/3 to 3/3 with stages, rendered in the terminal App
  status: pending
- id: checks
  content: fmt, clippy, tests, file-size check, changelog.d entry, git_ship
  status: pending
---

# Plan row progress for factory members

Make a channel member's plan row count finished steps and name the factory stage (planning, building, shipping) live, local or cloud, reaching N/N, by tracking the plan the factory builds on the hub and feeding it the member's todo lists, which cloud turns currently drop.

## Todos

- [ ] git_start_task 'plan row progress'
- [ ] Add PlanFile::follow_todos (id, content, position) with tests in aura-exec-tools
- [ ] Move map_outbound to hub/outbound.rs, map todos_updated to RemoteEvent::Todos, pass it in quiet follow, update wire test
- [ ] Add build_plan_prompt_on_machine seeding the todo list, with tests
- [ ] Add turn::written_plan and turn::todo_list (replay todo_write) with tests
- [ ] Create factory/plan_row.rs: PlanProgress in Flows, stage_label, with_stage, todos_updated, stage_moved
- [ ] Split cloud/forward into a dir, handle RemoteEvent::Todos (SetTodos + plan row) via turn_marks
- [ ] Wire after_cloud_turn/after_local_turn: follow final list, start tracking, seeded build prompt, stage_moved
- [ ] Overlay tracked progress and staged strip in MachinePlans::send, adopt after restart
- [ ] Keep the stage on SetPlan from sink plan_written/sync_plan
- [ ] channel_tasks member plan/progress from tracked plan
- [ ] Write tests/plan_row.rs walking 0/3 to 3/3 with stages, rendered in the terminal App
- [ ] fmt, clippy, tests, file-size check, changelog.d entry, git_ship

<!-- end of generated header: edit below -->

## Why the row sat at 0/7 with "plan"

RUS253 ran on a cloud machine. The row comes from `UiCommand::SetPlan`, and the terminal renderer (`renderer/plan_bar`) draws `PlanView::progress()` as the count. Under it, it writes `plan · <stage>`, or just `plan` when `PlanView.stage` is `None`. The desktop draws the same terminal `App`, so both share the bug. Several causes add up:

- **Todo updates never reach the hub for cloud turns.** The node sends every `todos_updated` progress frame. `map_outbound` in `aura-engine-cloud/src/hub/turn.rs` drops it (`_ => return None`), and `hub/tests/wire.rs` even asserts that. So nothing on the hub hears a cloud member mark a step done.
- **The machine's plan file is never synced.** Locally, `agent_events/sink.rs::sync_plan` mirrors each `todo_write` into the plan file. A cloud node has no such mirror. The cloud build prompt (`build_plan_prompt`) also says "Your todo list already holds its todos", which is false on a machine because nothing seeds the list there. After each turn, `refresh_machine_plans` re-reads the file, which still has every todo pending, so the row shows 0/7. A plan that is not finished also stays in the strip after the work ships.
- **Cloud strips never carry the stage.** `plan_mode::machine_plan_views` always builds views with `stage: None`, so the row says `plan`. Locally, the `SetPlan` sent by `sink.rs` (in `plan_written` and `sync_plan`) also drops the stage that `start_build` set. And no `SetPlan` goes out when the flow moves from Building to Shipping or ends.
- **channel_tasks finds no progress for cloud members.** Member progress is read from a hub task's `items`, and cloud turns never put a task on the hub's board. `plan` comes from `Flows::plan_of`, which is forgotten as soon as the flow ends.

So members do mark their steps (the node emits the lists). The harness loses those updates and never seeds or syncs the plan on the machine.

## How it will work

The hub tracks the plan each factory member builds and treats it as the truth for the row. The new module `event_loop/factory/plan_row.rs` holds a `PlanProgress` store: per agent, the plan path and a `PlanFile`. It is a field of `Flows` (`flow.rs`), so `subagents/mod.rs` (494 lines) is not touched. Entries outlive the flow until the next build starts, so the row and `channel_tasks` still show N/N after shipping.

Step statuses come from todo lists through a new shared `PlanFile::follow_todos(&mut self, items: &[TodoItem]) -> bool` in `aura-exec-tools/src/plan_tools/mod.rs`. Each plan todo takes its status from the list item with the same id. Failing that, it uses the item with the same trimmed content. When nothing matched and the list is as long as the plan, it goes by position. It never adds todos.

The row view is `view_of(path, plan, PlanTasks::default(), None)` with `stage` set from `Flows::stage` through a shared `stage_label` (`"Building"`, …), which `plan_mode::with_stage` also uses. Making `view_of` `pub(crate)` costs no lines in `plan_mode/mod.rs` (477 lines).

### Cloud members

- In `aura-engine-cloud`, `map_outbound` moves to a new `hub/outbound.rs`, because `turn.rs` has 495 lines. It maps `todos_updated` with a readable JSON list to a new `RemoteEvent::Todos(Vec<TodoItem>)`. `hub/follow.rs::take_frame` passes `Todos` through in quiet mode, as it does `Title`. The wire test now expects `Todos(vec![])` for `"[]"` and `None` for bad JSON.
- In aura-app, `cloud/forward.rs` becomes `cloud/forward/mod.rs` plus `forward/tools.rs`, which takes `show_tool` and `failure_hint` and keeps the file under 500 lines. `cloud/mod.rs` (500 lines) is unchanged. A `follows_todos` helper in `turn_marks.rs` handles `RemoteEvent::Todos`. It sends `SetTodos` so the cloud to-do drawer goes live too. Through the hub and agent of `extras.waiting`, it calls `plan_row::todos_updated`, which follows the list and sends `SetPlan(Some(view))` when it changed.
- `factory/turn.rs` gains two readers. `written_plan(messages, prompt)` returns the path and a `PlanFile` (name and todos) from the turn's successful `create_plan` call input. `todo_list(messages, prompt)` replays the turn's successful `todo_write` inputs with `apply_todo_write`. To support them, `calls_from` is rebuilt on a call list that keeps each call's input.
- `hooks::after_cloud_turn` changes in three places:
  - Before `turn_ended`, it follows the turn's `todo_list`, covering stream frames that were lost.
  - On `Next::Build`, it starts tracking from `written_plan`.
  - After `turn_ended`, it calls `plan_row::stage_moved(state, agent, before)`. While the agent is still in the flow, that sends the row with the new stage. When the flow ends with every todo closed, it sends "Plan complete: name" and `SetPlan(None)`, as a local build does. With todos still open, it sends the row with no stage.
- The cloud build prompt seeds the list. A new `build_plan_prompt_on_machine(path, todos: &[(String, String)])` in `aura-context-prompts/.../build_plan.rs` asks the model to call `todo_write` first with exactly those todos and ids (or the ids in the plan's frontmatter, when none are given), then mark each step as it goes. `hooks::build_work` takes the todos when they are known. `saved.rs` passes none.
- `MachinePlans` (`cloud/machine.rs`) captures `Arc<AgentHub>`. Before `machine_plan_views`, `send` overlays the tracked statuses on that plan's text: parse, `follow_todos`, `render`. While the agent is in the flow, the strip is the tracked plan with its stage, even at N/N. If nothing is tracked but `Flows::plan_of` names a plan the machine returned, tracking starts from the machine's text. That covers an app restart.

### Local members

- In `sink.rs`, `plan_written` and `sync_plan` set the stage on the view they send (`plan_row::with_stage(self.plan.hub.hub().as_deref(), agent, view)`).
- `hooks::after_local_turn` also calls `plan_row::stage_moved`. For local agents the view comes from the plan file (`plan_view`, synced by `finish_done_todos`) for `Flows::plan_of`. So the row comes back as `N/N · shipping` after the build turn's "Plan complete" cleared it. It goes away when the ship turn ends the flow (`send_plan_of`).

### channel_tasks

`member_stages` adds the tracked path and `(closed, total)` from `PlanProgress`. In `coordinator_view/tasks.rs`, `MemberStage` gets `progress: Option<(usize, usize)>`. A member's `plan` becomes `plan_of`, falling back to the tracked path, and its `progress` prefers the tracked value over the task-based one. That also shows N/N after the flow ends.

## Tests

- **Walk test (the done criterion):** `event_loop/tests/plan_row.rs` (registered in `tests/mod.rs`) uses the `typed_tasks` fixture pattern for a cloud member, all in one module.
  - `plan_first_in_cloud`, then `after_cloud_turn` with a planning conversation whose `create_plan` input has 3 todos. That queues the seeding build prompt and sends the row at 0/3 Building.
  - Three `plan_row::todos_updated` calls, each with a list closing one more step: rows at 1/3, 2/3 and 3/3, all Building.
  - `after_cloud_turn` for the build turn, unshipped: 3/3 Shipping.
  - `after_cloud_turn` for the ship turn, with a `git_ship` push: "Plan complete" and `SetPlan(None)`.
  - Every `SetPlan` it sent is fed in order into a real `aura_ui_terminal::App` (after `SetActiveAgent`) and rendered on a `TestBackend`. The rows must read `0/3` with `plan · building`, then `1/3`, `2/3` and `3/3` with `plan · building`, then `3/3` with `plan · shipping`, then no plan row.
  - A second case runs the same walk through `forward` with `RemoteEvent::Todos` frames, to prove the stream path.
- **Unit tests:**
  - `follow_todos`: matching by id, by content and by position, and never adding todos.
  - `written_plan` and `todo_list`, including a `merge: true` replay.
  - `map_outbound` for todos.
  - `follows_todos` in quiet follow mode.
  - The machine overlay, and the strip staying while Shipping.
  - The local sink's `SetPlan` carrying the stage (extend `tests/open_plan.rs`).
  - `channel_tasks` member progress taken from tracking.

## Decisions

- **Truth for the row:** the hub's tracked plan, fed by the member's own todo lists. The hub does not write the plan file on the machine. A write after the ship would leave the member's tree dirty, and `git_start_task` would then refuse its next task. Mirroring on the node during the turn is a follow-up.
- **Finished plans:** while the factory still has the member, the row stays, at N/N with "shipping". When the flow ends, a finished plan leaves the strip with "Plan complete", matching how local plans already behave. `channel_tasks` keeps showing N/N.
- **After an app restart:** tracking is rebuilt from the machine's plan text when the panels are next read. Live todo lists then restore the statuses, because each one carries the full list.

## Checks

From `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-app`, `-p aura-engine-cloud`, `-p aura-exec-tools`, `-p aura-context-prompts` and `-p aura-ui-terminal`, and `bash scripts/check_file_size.sh`. The changelog entry goes in `repos/aura-harness/changelog.d/plan-row-progress-stuck-at-0-n-rus263.md`.
