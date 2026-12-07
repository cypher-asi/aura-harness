---
name: 'TASKS: No Plan starts folded like plans'
overview: Plans in TASKS already start folded on main (RUS465). The one group header there that still starts open is No Plan, so make it start folded like every plan, while a fold the user makes, and Go to task, still open it.
created_at: 2026-12-06T03:49:42Z
author: 298824715dcef03f86b33ef5cc646fe16fdbb90711dd403d53423234baac039b
model: claude/claude-opus-5-5
machine: aura-rus569-2988
todos:
- id: default
  content: Make is_no_plan_open default to folded; update its doc and the tasks/mod.rs module doc
  status: pending
- id: helper
  content: Make open_every_plan also open No Plan groups
  status: pending
- id: tests-new
  content: 'Add tests: No Plan starts folded, a user''s open/fold sticks across updates'
  status: pending
- id: tests-fix
  content: Fix aura-ui-terminal tests that expected No Plan open; regenerate goldens
  status: pending
- id: desktop
  content: Open No Plan in the desktop tasks_paint_from_their_view test; fix other desktop failures
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, tests for both crates, check_file_size.sh
  status: pending
- id: ship
  content: Write the changelog.d entry and git_ship
  status: pending
---

# TASKS: No Plan starts folded like plans

Plans in TASKS already start folded on main (RUS465). The one group header there that still starts open is No Plan, so make it start folded like every plan, while a fold the user makes, and Go to task, still open it.

## Todos

- [ ] Make is_no_plan_open default to folded; update its doc and the tasks/mod.rs module doc
- [ ] Make open_every_plan also open No Plan groups
- [ ] Add tests: No Plan starts folded, a user's open/fold sticks across updates
- [ ] Fix aura-ui-terminal tests that expected No Plan open; regenerate goldens
- [ ] Open No Plan in the desktop tasks_paint_from_their_view test; fix other desktop failures
- [ ] Run fmt, clippy -D warnings, tests for both crates, check_file_size.sh
- [ ] Write the changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## What is already true

COO2's reading ("plans in TASKS start expanded") no longer holds on main. RUS465's commit `d7884a3be1` (an ancestor of this branch) made `TaskList::is_plan_open` in `crates/ui/aura-ui-terminal/src/app/tasks/selection.rs` fall back to folded, with tests and the changelog entry `tasks-tab-plans-collapsed-by-default-rus465.md`. The desktop's TASKS tab draws from that same `TaskList` (see `aura-desktop/src/shell/snapshot/panel_rest.rs`), so both UIs already list plans folded.

The user's words, "no plan in tasks should be collapsed by default like other plans", fit the one group header in TASKS that still starts open: the **No Plan** group. RUS465 left it open on purpose ("No Plan is not a plan"). `is_no_plan_open` still falls back to `true`. So the change is to fold No Plan by default too, using the same `no_plan_folds` map and `set_open` path every group header already uses. I posted this reading in the channel. If COO2 meant something else, the change is a one-line default and easy to undo.

## The change

- In `selection.rs`, `is_no_plan_open` falls back to `false`: `self.reveal || self.no_plan_folds.get(&day).copied().unwrap_or(false)`. Update its doc comment to "else folded, as plans are".
- `select_task` (Go to task) already writes `no_plan_folds.insert(day, true)` and opens containers through `set_open`, so jumping to a task still opens its No Plan group. A click toggles through `set_open` as before, and the user's choice sticks in `no_plan_folds` for the app's run, the same as for plans.
- Days stay open by default. A folded No Plan header still shows only when it has rows, as `grouping.rs` already decides.
- In `tasks/mod.rs`, update the module doc: the sketch shows `▸  No Plan`, and the fold-defaults paragraph says every plan and No Plan group starts folded and days start open.
- In `selection.rs`, the test helper `open_every_plan` also opens every No Plan group, by inserting `true` for each day that `rows` lists with a `TaskRow::Plan { plan: None, .. }` header. Before inserting, rebuild with reveal on, or iterate the built rows' days, so folded groups are found too. Update its doc to say it opens every group. Most tests about what sits under a group already call it.

## Tests

In `tasks/tests/plans.rs`, add `no_plan_starts_folded_and_keeps_the_users_fold`. A request with items and no plan lists as `["=Earlier", "+No Plan"]`. Toggling the header gives `-No Plan` with its items. A later `upsert` of another request keeps it open. Folding it again stays folded across another update. Also extend `every_plan_starts_folded_new_ones_too` so a request of no plan shows `+No Plan` beside the folded plans.

Many existing tests expect `-No Plan` with rows under it. Run `cargo test -p aura-ui-terminal` and fix each failure:
- If the test is about the rows under No Plan, open the group the way the user does: `open_every_plan`, or `toggle_row` / `click_task_row` on its header. The tests in `tasks/tests/by_day.rs`, `requests.rs`, `plans.rs`, `plan_files.rs`, `side_scope/tests.rs`, `renderer/tasks/tests.rs`, `renderer/tests/agent_commands.rs`, `side_panel_tabs.rs` and `app/tests/channel_tasks.rs` are likely affected.
- If the test only needs the header, expect `+No Plan`.
- `clicks_show_the_agent_and_fold_on_the_icon` and `selecting_a_folded_task_opens_its_group_and_item` in `plans.rs` toggle No Plan themselves, so flip their first toggle or drop it.
- Keep every test file under 500 lines.

Regenerate the terminal goldens under `crates/ui/aura-ui-terminal/src/app/tests/golden/` with `AURA_UPDATE_GOLDENS=1 cargo test -p aura-ui-terminal`. Review the diff: only No Plan groups should change, from open to folded.

On the desktop, `tasks_paint_from_their_view` in `aura-desktop/src/shell/snapshot/panel_rest.rs` lists a no-plan task whose wrapped title the test exists to paint. Before `same_both_ways`, click the No Plan header with `on_row` and a left press and release, as `open_channel` does, so the task row still shows. Then run `cargo test -p aura-desktop` and fix any other TASKS-dependent failures the same way.

## Checks and shipping

Run these from `repos/aura-harness`:
- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

Add `repos/aura-harness/changelog.d/tasks-tab-plans-collapsed-by-default-rus569.md`. Its heading is "### TASKS folds No Plan like its plans", with a `##### Changed` bullet: a day's No Plan group now starts folded like every plan, new days too; a click opens it and it stays as the user left it while the app runs; Go to task still opens it. Then `git_ship`.

## Decisions

- **The ask means the No Plan group.** Plans already start folded on main, so the remaining inconsistency is No Plan. If COO2 meant the opposite (plans open), say so; that would mean reverting RUS465.
- **Days stay open.** The date groups are not plans, and folding them would hide everything.
