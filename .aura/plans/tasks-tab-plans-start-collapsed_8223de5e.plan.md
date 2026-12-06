---
name: 'TASKS tab: plans start collapsed'
overview: Make every plan header in the TASKS tab start folded, new ones included, while the user's open/close choice per plan keeps sticking for the app's run. Only the default fold state changes; the plan-step linking RUS464 is on is left alone.
created_at: 2026-12-05T06:43:30Z
author: aab9e12d377f0ca14f171476f9654322f827cc5bede9728821e35e672acbab71
model: claude/claude-opus-5-5
machine: aura-rus465-aab9
todos:
- id: default-folded
  content: Make is_plan_open default to folded and drop the unused has_open_task plumbing
  status: pending
- id: docs
  content: Update the tasks/mod.rs module doc on fold defaults
  status: pending
- id: tests-new
  content: 'Add tests: every plan starts folded, user''s choice kept across updates'
  status: pending
- id: tests-fix
  content: Fix existing tests that assumed plans open on their own
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, cargo test -p aura-ui-terminal, check_file_size.sh
  status: pending
- id: ship
  content: Write the changelog.d entry and git_ship
  status: pending
---

# TASKS tab: plans start collapsed

Make every plan header in the TASKS tab start folded, new ones included, while the user's open/close choice per plan keeps sticking for the app's run. Only the default fold state changes; the plan-step linking RUS464 is on is left alone.

## Todos

- [ ] Make is_plan_open default to folded and drop the unused has_open_task plumbing
- [ ] Update the tasks/mod.rs module doc on fold defaults
- [ ] Add tests: every plan starts folded, user's choice kept across updates
- [ ] Fix existing tests that assumed plans open on their own
- [ ] Run fmt, clippy -D warnings, cargo test -p aura-ui-terminal, check_file_size.sh
- [ ] Write the changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## How it works today

The desktop's channel right panel draws TASKS through `aura-ui-terminal`'s `TaskList` (`crates/ui/aura-ui-terminal/src/app/tasks/`). Each plan header's fold comes from `TaskList::is_plan_open` in `selection.rs`:

```rust
self.reveal || self.plan_folds.get(&plan.path).copied()
    .unwrap_or_else(|| self.is_current(plan) || plan.has_open_todos() || has_open_task)
```

So a plan with todos left, open tasks in its group, or that is the plan being worked on opens on its own. That is why "Archived header: rows above stay put" shows its steps without a click. The user's choice is already kept in `plan_folds` (keyed by plan path, written by `set_open` on a toggle and by `select_task` when Go to task reveals a row), and it lives as long as the `TaskList`, so the "keep the choice" half already works; it just needs a test.

## The change

- In `selection.rs`, `is_plan_open(&self, plan)` falls back to `false` instead of the open-work rule: `self.reveal || self.plan_folds.get(&plan.path).copied().unwrap_or(false)`. The `reveal` pass and `select_task` stay as they are, so Go to task still opens the plan holding its task.
- In `grouping.rs`, `build_rows` calls `self.is_plan_open(plan)`.
- In `group_body.rs`, `has_open_task` has no reader left, so remove it from `GroupBody` and `AgentRequests`. `group_body` returns its rows; `todo_rows` and `agent_rows` stop collecting trees, and `round_rows` in `items.rs` stops returning its trees (it still uses them for the round's own default). Keep these edits to the removal so they don't overlap RUS464's work on todo links.
- Day headers, the No Plan group, rounds, todos, items and tasks keep their defaults: the assignment is about plans, and the date group must stay open. No Plan is not a plan, so it stays open by default.
- Update the module doc in `tasks/mod.rs` (the "start open" paragraph and the sketch, where plans now show `▸` until opened).

## Tests

Many existing tests list rows under a plan and assume it opens on its own. Add a helper `open_plans(&mut TaskList)` in `tasks/tests/support.rs` that marks every listed plan open in `plan_folds` and rebuilds, and call it in the tasks-module tests that are about what sits under a plan (or update their expected shapes to `+plan` when the test is about the header). Tests outside the module (`app/tests/channel_tasks.rs`, `channel_task_agents.rs`, `wheel_every_list`, `side_scope/tests.rs`, `renderer/tasks/tests.rs`, `renderer/tests/*`) open plans the way the user does, by toggling the plan row, or take the folded shape when they only need the header.

Replace `plans_with_open_work_start_open_and_done_ones_folded` and `the_current_plan_comes_first_and_starts_open_even_when_done` in `tasks/tests/plans.rs` with:

- `every_plan_starts_folded`: plans with todos left, with an open task, done, and the current plan all show `+name` under an open day; a plan that arrives later through `upsert_plan` / `set_current_plan` is folded too, and the current plan still comes first.
- `a_plan_the_user_opens_or_folds_stays_so`: toggle a plan open, then push new plans and tasks (`set_plans`, `upsert`), and it is still open with its todos showing; fold it again and it stays folded across another update.

## Checks and shipping

From `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, and `bash scripts/check_file_size.sh`. Add `repos/aura-harness/changelog.d/tasks-tab-plans-collapsed-by-default-rus465.md` ("### TASKS lists its plans folded", `##### Changed`: every plan starts folded under its open day, new ones too; a plan the user opens or folds stays that way while the app runs). Then `git_ship`.
