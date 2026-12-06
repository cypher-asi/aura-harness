---
name: Link VM plans to their tasks and step progress
overview: Cloud members' turns get put on the hub's task board, linked to the plan they write or build. A plan read from a member's machine takes its step statuses from the todo lists in the member's record that the hub already copied, so finished plans read N/N, older plans included.
created_at: 2026-12-05T06:45:59Z
author: 72932d3e6c6de4a5f17b04e1f6a108e0f5058f1d1cf8caaa7ff4565a787bf3c0
model: claude/claude-opus-5-5
machine: aura-rus464-7293
todos:
- id: board-api
  content: Add TaskBoard::is_working; create cloud/board.rs with begin/end and the touch/set_items hooks
  status: pending
- id: wire-cloud
  content: Call board::begin in submit::run_prompt, touch on ToolStart in forward, set_items in follows_todos, board::end in ended.rs
  status: pending
- id: record-lists
  content: 'Add record_loader/plan_progress.rs: recorded_plan_lists and recorded_plans_of with PLAN_SCAN_LIMIT'
  status: pending
- id: machine-views
  content: Add plan_row::with_recorded and machine_views; use them in MachinePlans::send
  status: pending
- id: tests
  content: 'Add tests: record_loader plan_progress, event_loop machine_plan_progress and cloud_plan_tasks'
  status: pending
- id: ship
  content: Write the changelog.d entry; run fmt, clippy -D warnings, aura-app tests, check_file_size; git_ship
  status: pending
---

# Link VM plans to their tasks and step progress

Cloud members' turns get put on the hub's task board, linked to the plan they write or build. A plan read from a member's machine takes its step statuses from the todo lists in the member's record that the hub already copied, so finished plans read N/N, older plans included.

## Todos

- [ ] Add TaskBoard::is_working; create cloud/board.rs with begin/end and the touch/set_items hooks
- [ ] Call board::begin in submit::run_prompt, touch on ToolStart in forward, set_items in follows_todos, board::end in ended.rs
- [ ] Add record_loader/plan_progress.rs: recorded_plan_lists and recorded_plans_of with PLAN_SCAN_LIMIT
- [ ] Add plan_row::with_recorded and machine_views; use them in MachinePlans::send
- [ ] Add tests: record_loader plan_progress, event_loop machine_plan_progress and cloud_plan_tasks
- [ ] Write the changelog.d entry; run fmt, clippy -D warnings, aura-app tests, check_file_size; git_ship

<!-- end of generated header: edit below -->

## What the channel's TASKS tab reads today

The channel's TASKS tab, in the right panel, lists the plans and tasks of the agent on screen. For the coordinator, that is the channel's folder. For a cloud member, it is the plans read from its machine (`cloud/machine.rs`, `MachinePlans::send`) plus the tasks the hub's `TaskBoard` keeps in the member's project folder (`tasks/board.rs`). The panel puts a task under a plan when `TaskView.plan` matches the plan's path, or when a plan todo names the task (`ui/aura-ui-terminal/src/app/tasks/grouping.rs`). The grouping is fine. The data reaching it is wrong in two ways.

## Cause 1: the hub never puts a cloud member's turns on the task board

A local turn records its task through `turns/board.rs`. `begin_task` starts the request, the event sink calls `TaskBoard::touch`, `set_items` and `set_plan` (`agent_events/sink.rs`), and `end_request` closes it. A cloud turn takes a separate path: `cloud/submit.rs` starts it, `cloud/forward.rs` streams it, and `cloud/ended.rs` settles it. That path calls none of those methods. A cloud member's machine keeps no `.aura/tasks` either. So a cloud member's work never becomes a task anywhere, and nothing can be grouped under its plan.

The fix is to give cloud turns the same task records, kept in the member's project folder, which is the folder `plan_row::show_on_board` already uses:

- A new `cloud/board.rs` gets a `begin` called from `run_prompt` once `note_prompt` has run. `Request::Resume` (a ship prompt or a notice) calls `resume_request`. Otherwise it calls `begin_request` with the member's registry name. While the factory flow is at `Building`, the request carries `plan_of(agent)` and `builds = true`, so the panel shows it as the plan's own header and its items are the plan's todos. If the board still holds a current task for the agent (a held turn being retried), it is kept and no second request starts. That needs a small `TaskBoard::is_working`.
- `cloud/forward.rs` touches the task on the first `ToolStart`, so a turn that only answers makes no task, as for local turns. `turn_marks::follows_todos` also calls `set_items` with each streamed list's ids.
- `board::end` is called from `ended.rs` after the held check and before `after_cloud_turn`. It calls `set_plan` when the copied conversation wrote a plan (`factory::turn::wrote_plan`), takes the final list from `turn::todo_list`, and then calls `end_request`. A stop (`STOPPED`) ends the task cancelled, any other failure ends it failed, and a turn with no outcome is treated as failed. The summary comes from `summary_of(said)`.

Local worktree members already record their tasks with the right plan path in their own worktree, so they need no change. The report will say that the coordinator's view lists only the channel's folder.

## Cause 2: step statuses on a machine never move, and the hub's overlay is lost

On a local machine, the event sink mirrors each todo list into the plan file (`sync_todo_list`). A cloud machine's node does no such thing, so every plan file there keeps all of its todos `pending`. The hub covers this with `PlanProgress`, but only in memory, only for the one plan the factory is building, and only while it builds. After an app restart `adopt` reloads that plan from the machine's pending text. Every other plan is always 0/N. That is why "Fix flaky channel_queue_clear test 0/6" and "Deterministic to-do drawer tests 0/5" never move.

The hub already copies each cloud agent's record, and that record holds every `create_plan` and `todo_write` execution with its arguments. That is enough to rebuild each plan's statuses for new and existing plans alike:

- A new `record_loader/plan_progress.rs` gets `recorded_plan_lists(entries) -> HashMap<String, Vec<TodoItem>>`. It replays the record from oldest to newest. A successful `create_plan` starts that plan's segment, with the path read by `plan_path_from_output`. Each approved, non-error `todo_write` is applied with `apply_todo_write`, which keeps the merge semantics, and its result becomes the latest list of the current segment's plan. It also gets `recorded_plans_of(store, agent)`, which scans the tail with a new `PLAN_SCAN_LIMIT` of 4000 entries and returns those lists together with `latest_plan_path_in` from the same scan. `lists.rs` is at 499 lines, so the new code goes in its own module.
- `plan_row` gets `with_recorded(plans, &lists)`. It runs `PlanFile::follow_todos` on each machine plan that has a recorded list and re-renders the text when a status changed.
- `MachinePlans::send` replaces its `latest_plan_path` blocking read with `recorded_plans_of`. It applies `with_recorded` before `plan_row::with_progress`, so the live in-memory overlay, which is never older, still wins, and `adopt` after a restart reads the repaired text. This sync pipeline is pulled into one function, `machine_views`, so a test can drive it.

Matching only goes by path within the agent's own record, so plans other agents wrote on the same machine are left alone. Plans written before the scanned tail stay as they are. The report will name that limit.

## Tests and checks

- `record_loader/tests/plan_progress.rs`: given a create_plan for A, a full todo_write, a merge that completes A, then a create_plan for B with its own list, A ends completed and B keeps its own statuses.
- `event_loop/tests/machine_plan_progress.rs`: the regression test for the 0/N bug. It appends a member's create_plan and todo_write executions to the fixture store and runs `machine_views` with the machine's pending text. It expects 3/3, where the current code gives 0/3. It also checks that a plan from another author stays as it is.
- `event_loop/tests/cloud_plan_tasks.rs`: the regression test for cause 1, built on `inbox::channel_with_member`. A planning turn goes through `board::begin`, a `ToolStart` and `Todos` through `forward_marking_waits`, then `board::end`, and the test expects a task in the member's folder whose `plan` is the written path. After `after_cloud_turn` queues the build, the build turn's task has `builds` set and the same plan, its items follow the streamed list, and it ends completed. The coordinator on screen in that folder receives `UpsertTask` for both.
- A changelog entry in `repos/aura-harness/changelog.d/<branch suffix>.md` explains both fixes.
- Run `cargo fmt`, `cargo clippy -p aura-app --all-targets -- -D warnings`, `cargo test -p aura-app` (the new tests plus `plan_row`, `tasks` and `record_loader`) and `bash scripts/check_file_size.sh` from `repos/aura-harness`, then `git_ship`.

## Decisions

- The link is made on the hub, from data it already gets: the stream, the copied conversation and the copied record. The node is not changed, so machines on an older node are fixed too.
- The UI is not changed. RUS458 and RUS460 are editing the drawer and the plan section, and the grouping is already correct.
- Agents a cloud member spawns on its machine still get no task rows. That is follow-up work.
