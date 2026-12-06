---
name: Workflows app polish
overview: Make WORKFLOWS behave like the other agents-panel apps in the terminal UI and the desktop. Its rows become name plus node count on top and the last run underneath. The first workflow opens when the app does. The open workflow stays with WORKFLOWS when the user leaves and comes back. The app's own key commands and hint text go.
created_at: 2026-12-05T04:03:31Z
author: c23fd7691dfe69a339116b9928f11fb8e97945d416f2f85f7274dae2f89d733b
model: claude/claude-opus-5-5
machine: aura-rus441-c23f
todos:
- id: gate
  content: Add App::workflow_on_screen and gate render, input slot, side column, sandbox, keys, mouse and hosted_workflow on it; Esc no longer closes
  status: pending
- id: auto-open
  content: Open the highlighted/first workflow on showing WORKFLOWS and on list arrival; open a just-made one; close a vanished canvas
  status: pending
- id: give-way
  content: 'apply_active_agent: WORKFLOWS gives way to the agent''s app on a switch, as BENCH'
  status: pending
- id: rows
  content: 'Rows: name + node count at right, last run underneath; adjust workflow_canvas.rs'
  status: pending
- id: hints
  content: Drop key hints from empty message, placeholder and send refusal in apps/empty.rs
  status: pending
- id: tests-tui
  content: 'Terminal tests: workflows/tests.rs, workflows_panel.rs, workflow/tests.rs, sync_tests opened()'
  status: pending
- id: tests-desktop
  content: 'Desktop tests: canvas/workflow_tests.rs gate test and app() setup; panel_items node count assertions'
  status: pending
- id: docs
  content: STYLEGUIDE Workflows + canvas sections, apps/mod.rs and module docs, changelog fragment
  status: pending
- id: checks
  content: fmt, clippy -D warnings, crate tests, file-size check, then git_ship
  status: pending
---

# Workflows app polish

Make WORKFLOWS behave like the other agents-panel apps in the terminal UI and the desktop. Its rows become name plus node count on top and the last run underneath. The first workflow opens when the app does. The open workflow stays with WORKFLOWS when the user leaves and comes back. The app's own key commands and hint text go.

## Todos

- [ ] Add App::workflow_on_screen and gate render, input slot, side column, sandbox, keys, mouse and hosted_workflow on it; Esc no longer closes
- [ ] Open the highlighted/first workflow on showing WORKFLOWS and on list arrival; open a just-made one; close a vanished canvas
- [ ] apply_active_agent: WORKFLOWS gives way to the agent's app on a switch, as BENCH
- [ ] Rows: name + node count at right, last run underneath; adjust workflow_canvas.rs
- [ ] Drop key hints from empty message, placeholder and send refusal in apps/empty.rs
- [ ] Terminal tests: workflows/tests.rs, workflows_panel.rs, workflow/tests.rs, sync_tests opened()
- [ ] Desktop tests: canvas/workflow_tests.rs gate test and app() setup; panel_items node count assertions
- [ ] STYLEGUIDE Workflows + canvas sections, apps/mod.rs and module docs, changelog fragment
- [ ] fmt, clippy -D warnings, crate tests, file-size check, then git_ship

<!-- end of generated header: edit below -->

## How it works today

WORKFLOWS lives in `crates/ui/aura-ui-terminal` (repos/aura-harness). The list state and actions are in `src/app/apps/workflows/`, the rows in `src/renderer/agents/workflows.rs`, the open canvas in `src/app/workflow/` with its screen in `src/renderer/workflow.rs`. The desktop wraps the same `App`. It paints the rows from their `ListView` and draws the canvas itself through `App::hosted_workflow` (`aura-desktop/src/shell/refresh.rs`).

Four things differ from the other apps:

- **Rows.** The first line is the dot, the name, the ignition as a muted detail and `next 14:00` at the right. The second line is `last run ok · 5 minutes ago · 7 nodes`.
- **Opening.** Nothing opens on arrival. The chat says "Pick a workflow on the left…".
- **Leaving.** Once a workflow's canvas is up (`App::workflow` is `Some`), `render_content_panels` draws the workflow screen whatever app is in front. So CHANNELS or PROJECTS still show the canvas. `workflow_key`, `workflow_mouse`, `hosted_workflow`, the input slot and the right-column checks (`side_column.rs`, `view_state.rs`) all test only `self.workflow.is_some()`, so they keep taking keys, the pointer and the desktop's canvas in other apps. Also, an agent put on screen from a run log's `open chat` stays hidden behind WORKFLOWS. BENCH gives way to PROJECTS in that case.
- **Keys and hints.** `apps/empty.rs` advertises `n new · r rename · c duplicate · x delete · e on/off · g run` in the placeholder and the empty message, though no such keys exist. The send refusal points at "its keys". Esc with the runs showing closes the workflow, which no other app does to its view.

## The changes

**One gate for the canvas.** Add `App::workflow_on_screen()` in `src/app/workflow/mod.rs`: true when `agents_tab == AgentsTab::Workflows` and a workflow is open. Use it in these places:

- `renderer/mod.rs` (`render_content_panels`) and `renderer/input_slot.rs`.
- `side_column_place` in `side_column.rs` and `sandbox_panel_wanted` in `view_state.rs`.
- `workflow_key` and `workflow_mouse` in `app/workflow/input.rs`.
- `hosted_workflow`, which returns `None` while another app is in front, so the desktop stops drawing the canvas over it.

The open workflow, its canvas view, panel and runs are kept while the user is away. Coming back to WORKFLOWS shows them again, with the list re-asked as today. `workflows.open` already survives a list that still has it.

**The first workflow opens.** In `apps/workflows/mod.rs`:

- `show_workflows_app` opens the highlighted workflow, else the first, when the list is loaded and none is open.
- `set_workflows` does the same when a list arrives with WORKFLOWS in front and none is open, so the first visit opens the first workflow once the store answers.
- A workflow just made (Create or Duplicate, via `created`) opens once listed, not only highlighted.
- An open workflow gone from the list now also closes its canvas (`close_workflow_graph`), and the highlighted one opens in its place, as BENCH shows the next benchmark.

**An agent put on screen moves the user to it.** In `switching.rs` (`apply_active_agent`), a switch to another agent while WORKFLOWS is in front calls `follow_into_agent_app`, as BENCH's case does. A run log's `open chat` link or a notification jump then shows the agent in PROJECTS (or ARCHIVE), and the workflow waits for the user's return.

**The rows.** In `renderer/agents/workflows.rs`, `workflow_item` builds:

- the dot and name, with `RowEnd::Text(nodes_text(row))` at the right (`7 nodes`, `1 node`) and no detail;
- a muted second row from `last_run_text`, now without the node count (`last run ok · 5 minutes ago`, `never run`).

`renderer/workflow_canvas.rs` (the "Opening its canvas…" view) keeps showing the ignition and next run, and appends the node count to its last-run line. The desktop paints the same `ListItem`, so it follows.

**No keys or hints of its own.** In `apps/empty.rs`:

- The empty message drops the key list ("Pick a workflow on the left to open it.").
- The placeholder while a workflow is open becomes `A workflow has no chat; / runs a command`, as BENCH's does.
- The send refusal becomes `A workflow has no chat`.

In `app/workflow/input.rs`, Esc no longer closes the workflow. It still steps the panel back from a log or settings to the runs.

## Decisions

These choices go in the docs and the report:

- **Second row.** Only the last run, as asked. The ignition and next run leave the list and stay in the main area's title and opening view.
- **"Selected".** Selected means open in the main area, as CHANNELS opens its channel: the lit row is the open workflow.
- **Canvas keys stay.** Delete removes a node, arrows pan, Alt+arrows nudge, `+`/`-` zoom, and Esc backs out of a log or settings. Delete is the only way to remove a node, and these keys belong to the canvas, as GRAPH's do to the flow view. Only the app-level commands go: the advertised letters and Esc closing the workflow. `docs/cli.md`'s "an open workflow's canvas" takes keys therefore stays true.
- **No saving across runs.** The open workflow is remembered within a run only, like BENCH. Only CHANNELS and PROJECTS persist across runs (`LastSelection`).
- **Leaving for an agent.** WORKFLOWS gives way to the agent's app when the session puts another agent on screen, matching BENCH and the `apps/mod.rs` rule.

## Tests

Terminal, in `src/app/apps/workflows/tests.rs`:

- Update `a_click_opens_the_workflow_in_the_main_area` and `a_new_workflow_is_highlighted_once_listed` for auto-open.
- New test: the first workflow opens with the app, and the next one opens when the open one leaves the list.
- New test: leaving for CHANNELS and coming back keeps the open workflow.
- New test: an agent put on screen brings PROJECTS forward and the workflow waits.
- New test: no keys of its own. Typing `nrcxeg` sends nothing, Esc keeps the workflow open, and the placeholder and empty message name no keys.

Terminal, in `src/renderer/tests/workflows_panel.rs`:

- Rows show the name with `7 nodes` at the right end and `last run ok · 5 minutes ago` / `never run` under it.
- The next run shows in the main area.
- The first workflow is open and lit on arrival.
- A render after switching to CHANNELS shows the channels app, not `RUNS · nightly`, and switching back shows it again.

Terminal, other existing tests:

- `src/app/workflow/tests.rs`: `opened()` brings WORKFLOWS to the front first. New test: Delete in another app leaves the canvas's node alone.
- `src/app/workflow/sync_tests.rs`: `opened()` relies on the auto-open instead of calling `open_workflow` again, still expecting `[List, Open, History]`.

Desktop:

- `aura-desktop/src/canvas/workflow_tests.rs`: `app()` selects `PaneTab::Agents(AgentsTab::Workflows)` first. New test: `hosted_workflow` is `None` with CHANNELS in front and back once WORKFLOWS returns.
- `aura-desktop/src/shell/snapshot/panel_items.rs`: assert `7 nodes` and `never run` are painted.
- The aura-app end-to-end `event_loop/tests/workflows/list.rs` should pass unchanged. Re-run it.

## Docs and changelog

- `STYLEGUIDE.md` "Workflows" section: new row description and text diagram, opening the first workflow, staying open across app switches, no keys of its own. Its canvas section line "Esc goes back to the runs, then closes the workflow" changes too.
- `src/app/apps/mod.rs` module docs: a WORKFLOWS bullet.
- Module docs in `apps/workflows/mod.rs`, `renderer/agents/workflows.rs` and `app/workflow/mod.rs`.
- `docs/design-system.md` does not describe these rows or keys and stays.
- Changelog fragment: `repos/aura-harness/changelog.d/workflows-app-polish-rus441.md`, named after the current branch `aura/workflows-app-polish-rus441`, which was made fresh off main for this task.

## Checks

From `repos/aura-harness`:

- `cargo fmt`
- `cargo clippy -p aura-ui-terminal -p aura-desktop -p aura-app --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`
- `cargo test -p aura-app workflows`
- `bash scripts/check_file_size.sh`

Then `git_ship`.
