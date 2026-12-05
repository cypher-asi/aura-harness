---
name: Todos follow live in the tasks panel and plan view
overview: 'Close three places where an agent''s todo progress stops before it reaches the screen: the open plan document, a cloud member''s plan in the TASKS tab, and a member''s report waiting for the coordinator''s next model call. Each fix comes with a test that shows the stale todos.'
created_at: 2026-12-04T15:26:25Z
author: 4dd4e7612e6c813ce4da6b67bb5cc7924a7eb7df79e9a8504a72d4dd1c0d4cf4
model: claude/claude-opus-5-5
machine: aura-rus354-4dd4
todos:
- id: ui-follow
  content: Add PlanDoc::follow and App::follow_open_plan; hook SetPlan/UpsertPlan/SetPlans and remote open
  status: pending
- id: ui-test
  content: 'Tests in plan_files.rs: open doc follows SetPlan, ignores other paths, remote open takes listed states'
  status: pending
- id: cloud-tasks
  content: plan_row::todos_updated and cloud stage_moved also call TaskBoard::show_plan on the member's folder
  status: pending
- id: cloud-test
  content: 'plan_row.rs test: coordinator on screen gets UpsertPlan 1/3..3/3 as the cloud build streams'
  status: pending
- id: reports-start
  content: LoopState::observe_arrived_reports called in run_task after LoopState::new
  status: pending
- id: reports-test
  content: 'report_tests.rs: a report in the turn''s prompt completes the todo and emits todos_updated before sampling'
  status: pending
- id: checks
  content: fmt, clippy, crate tests, check_file_size.sh, changelog entry, git_ship
  status: pending
---

# Todos follow live in the tasks panel and plan view

Close three places where an agent's todo progress stops before it reaches the screen: the open plan document, a cloud member's plan in the TASKS tab, and a member's report waiting for the coordinator's next model call. Each fix comes with a test that shows the stale todos.

## Todos

- [ ] Add PlanDoc::follow and App::follow_open_plan; hook SetPlan/UpsertPlan/SetPlans and remote open
- [ ] Tests in plan_files.rs: open doc follows SetPlan, ignores other paths, remote open takes listed states
- [ ] plan_row::todos_updated and cloud stage_moved also call TaskBoard::show_plan on the member's folder
- [ ] plan_row.rs test: coordinator on screen gets UpsertPlan 1/3..3/3 as the cloud build streams
- [ ] LoopState::observe_arrived_reports called in run_task after LoopState::new
- [ ] report_tests.rs: a report in the turn's prompt completes the todo and emits todos_updated before sampling
- [ ] fmt, clippy, crate tests, check_file_size.sh, changelog entry, git_ship

<!-- end of generated header: edit below -->

## How todo progress reaches the screen today

An agent's todo list lives in the agent loop (`crates/agent/aura-agent/src/agent_loop/state/mod.rs`). Each change to it goes out as a `todos_updated` progress event: after a `todo_write`, after a `task`/`assign` call, or after a report line (`<task_report todo_id=… ok="true"/>`) is read from the conversation.

- **Local agents.** `UiCommandSink::on_progress` (`crates/surface/aura-app/src/event_loop/agent_events/sink.rs`) sets the task board's items (`TaskBoard::set_items`). It sends `SetTodos`. While the agent builds a plan, `sync_plan` writes the statuses into the `.plan.md` frontmatter and sends `UpsertPlan` (TASKS tab) and `SetPlan` (plan row).
- **Cloud members.** The machine streams `RemoteEvent::Todos`. `follows_todos` (`event_loop/cloud/turn_marks.rs`) sends `SetTodos`, then `plan_row::todos_updated` (`event_loop/factory/plan_row.rs`). That function moves the plan the hub keeps (`PlanProgress`) and sends `SetPlan` to the member's own view. Nothing on the machine updates its plan file.

## Where it stops

1. **The open plan document is a snapshot.** `App::open_plan_doc` and `show_sandbox_file` (`crates/ui/aura-ui-terminal/src/app/plan_doc/mod.rs`, `app/remote_files.rs`) parse the file once into `DetailView::Plan(PlanDoc)`. `SetPlan`, `UpsertPlan` and `SetPlans` (`app/commands/workspace.rs`) only touch `task_list`, so an open plan never changes after it opens. A cloud member's plan is worse: it opens from the machine's file, which stays all-pending for the whole build. So its plan view shows nothing done even after the work finishes.
2. **A cloud member's progress never reaches the TASKS tab on screen.** A local member's `sync_plan` calls `TaskBoard::show_plan`, which sends `UpsertPlan` to whichever agent is on screen in that folder (the channel's TASKS). The cloud path, `plan_row::todos_updated` and the cloud branch of `stage_moved`, sends `SetPlan` only to the member's own view. So the channel's tasks panel keeps the plan at 0/N.
3. **A report only lands after the next model reply.** A member's report reaches the coordinator as the prompt of a new turn. `observe_task_reports` runs only inside `observe_todo_writes`, after a model response (`sampling.rs`). So the todo stays open in the drawer, the TASKS tab and the plan for the length of the first model call. If that call fails, it stays open until a later turn.

## The fix

**Plan document follows the plan (UI, `aura-ui-terminal`).**
- Add `PlanDoc::follow(&mut self, view: &PlanView) -> bool` in `app/plan_doc/mod.rs`. It applies when `view.path` names this document: `doc.path == view.path`, or `doc.file` ends with `view.path` component-wise. It then copies each todo's state, by position when the counts match, else by the trimmed first line of content. Returns whether a state changed.
- In `workspace_ui_command`, after `SetPlan(Some(view))`, `UpsertPlan(view)` and `SetPlans(views)`, pass each view to a new `App::follow_open_plan(&PlanView)`. That function updates the open `DetailView::Plan` and asks for a redraw.
- When a **remote** plan document opens (`show_sandbox_file`), apply the listed copy from `task_list.plans()` with `follow`. The machine's file lags, and the hub's listed copy (built with `plan_row::with_progress`) is the truth. A local document opens from its file as it does today: the file is what `sync_todo_list` keeps current.
- If `plan_doc/mod.rs` goes over 500 lines, move `follow` into `plan_doc/follow.rs`.

**Cloud progress reaches the TASKS tab (app).**
- In `plan_row::todos_updated` and in the cloud branch of `plan_row::stage_moved`, show the row's view on the task board as well: `hub.factory.tasks.show_plan(&folder, view.clone())`, with `folder` from `lock(&hub.registry).project_folder(agent)`. This matches what `sync_plan` does for a local member. Then send `SetPlan` as now. Update the module doc to say so.

**Reports land at turn start (agent loop).**
- Add `LoopState::observe_arrived_reports(&mut self, event_tx)` in `state/mod.rs`: `if self.observe_task_reports() { self.emit_todos(event_tx) }`. Call it in `run_task` (`agent_loop/task.rs`) right after `LoopState::new`, with `ctx.event_tx`. `task_reports_seen` advances, so `observe_todo_writes` doesn't apply the same lines twice.

## Tests (each fails without its fix)

- **`aura-ui-terminal`, `app/tasks/tests/plan_files.rs`.**
  - Open `a.plan.md` (two pending todos) as a document, then send `SetPlan` with `[Done, Todo]`. Assert the open doc's first todo is `Completed`.
  - `UpsertPlan` for another path leaves it alone.
  - For a remote sandbox, `SetPlans` listing `a` as `[Done, Todo]`, then opening the machine's all-pending file, shows the first todo done. Use the remote helpers in `app/remote_files.rs` tests as the model.
- **`aura-app`, `event_loop/tests/plan_row.rs`.** With the coordinator on screen in the member's project folder (registered through `hub.factory.tasks.send_all`, as `tasks/tests/mod.rs` does), stream the cloud build's todo lists. Assert an `UpsertPlan` reaches the coordinator with the plan at 1/3, 2/3 and 3/3.
- **`aura-agent`, new `agent_loop/state/report_tests.rs`** (registered beside `assign_tests`). Start with a todo `t1` in progress, and messages ending in a user prompt that carries `task_report_line("t1", true, Some(&[]))`. Assert that `observe_arrived_reports` completes `t1` and sends one `todos_updated` progress event with it completed, before any model call.

## Checks and shipping

From `repos/aura-harness`, run:
- `cargo fmt`
- `cargo clippy -p aura-ui-terminal -p aura-app -p aura-agent --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal --lib plan_files`
- `cargo test -p aura-app --lib plan_row`
- `cargo test -p aura-agent --lib report_tests`
- the full tests of those three crates
- `bash scripts/check_file_size.sh`

Add `repos/aura-harness/changelog.d/task-todos-not-updating-when-completed-rus354.md`, then `git_ship`.

## Decisions

- A local plan document opens from its file, not from the listed copy: the file is written before any view is sent, so the listed copy can only be older. Remote documents take the listed copy, since the machine's file never moves.
- Plan todos are matched by position first, then by content, the same way `PlanFile::follow_todos` does. Ids are not in `PlanView`.
- No new UI command and no change to the wire protocol. The existing `SetPlan`/`UpsertPlan`/`SetPlans` now also drive the open document.
