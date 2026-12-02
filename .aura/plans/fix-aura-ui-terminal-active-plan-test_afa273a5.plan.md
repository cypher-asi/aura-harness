---
name: Fix aura-ui-terminal active plan test
overview: Update `test_active_plan_shows_in_the_side_panel_not_above_the_input` to open the TASKS tab itself, matching the intended behaviour change in d35154b46 that no longer switches the side panel to TASKS when a plan arrives.
created_at: 2026-12-01T23:38:34Z
author: 799243d8483b34f4a022b32e1d382e71fc040b9e534c4ec93dffc8cdada1793b
model: claude/claude-opus-5-5
machine: aura-rus216-7992
todos:
- id: fix-test
  content: Open TASKS in test_active_plan_shows_in_the_side_panel_not_above_the_input before SetPlan
  status: pending
- id: changelog
  content: Add changelog.d/fix-main-s-failing-aura-ui-terminal-plan-rus216.md
  status: pending
- id: verify
  content: Run fmt check, clippy for aura-ui-terminal, and cargo test -p aura-ui-terminal --lib
  status: pending
- id: ship
  content: Ship through git_ship and report to COO2
  status: pending
---

# Fix aura-ui-terminal active plan test

Update `test_active_plan_shows_in_the_side_panel_not_above_the_input` to open the TASKS tab itself, matching the intended behaviour change in d35154b46 that no longer switches the side panel to TASKS when a plan arrives.

## Todos

- [ ] Open TASKS in test_active_plan_shows_in_the_side_panel_not_above_the_input before SetPlan
- [ ] Add changelog.d/fix-main-s-failing-aura-ui-terminal-plan-rus216.md
- [ ] Run fmt check, clippy for aura-ui-terminal, and cargo test -p aura-ui-terminal --lib
- [ ] Ship through git_ship and report to COO2

<!-- end of generated header: edit below -->

## Why the test fails

The user's push `d35154b46` ("Leave the side panel on the tab you opened when a plan arrives") took out the `show_side_tab(SidePanelTab::Tasks)` call from `cmd_set_plan` in `crates/ui/aura-ui-terminal/src/app/commands/workspace.rs`. The change was on purpose: the commit adds a changelog fragment (`keep-side-tab-when-a-plan-changes.md`) and rewrites `a_new_plan_opens_the_tasks_tab_but_its_updates_do_not` into `a_plan_leaves_the_open_side_tab_alone`. It missed one renderer test. `renderer::tests::side_panel_tabs::test_active_plan_shows_in_the_side_panel_not_above_the_input` sends a `SetPlan` and expects the plan in the right half of the screen. That only worked because `SetPlan` used to open TASKS.

On main the side panel now stays on its default tab, so the first row naming the plan is the plan bar under the chat body (`▤ Edit the MNDA requirement 0/2`), which is in the left half. The assertion at line 302 fails. On the parent commit (`1cbbe1af6`) the test passed. I ran `cargo test -p aura-ui-terminal --lib` on main: 1831 passed, 1 failed (this test), 4 ignored. No other aura-ui-terminal lib test fails.

This means the test is out of date. The code has no regression, so the fix goes in the test only.

## The change

- In `crates/ui/aura-ui-terminal/src/renderer/tests/side_panel_tabs.rs`, have the test open TASKS itself before drawing, using `app.select_pane_tab(PaneTab::Side(SidePanelTab::Tasks))` as `tasks_tab()` in the same file does. Opening it before the `SetPlan` matches the user flow (TASKS is open, then a plan arrives) and also checks that the plan doesn't move the user off the tab.
- Add a one-line comment saying a plan no longer opens TASKS, so the test opens it.
- The assertions stay the same. With TASKS open, the side panel lists the plan near its top, above the plan bar, so the first matching row is in the right half again. No row starts with `PLAN `.

## Changelog, checks and ship

- Add `repos/aura-harness/changelog.d/fix-main-s-failing-aura-ui-terminal-plan-rus216.md`, a `Fixed` entry saying the test now opens TASKS itself.
- Run `cargo fmt --all -- --check`, `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings` and `cargo test -p aura-ui-terminal --lib` from `repos/aura-harness`.
- Ship with `git_ship`. Nothing touches aura-desktop's test helpers, `paint::panels`, `start_work.rs` or `fs_tools/cmd/wait.rs`.
