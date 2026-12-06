---
name: 'Workflows canvas: menus, pins, play, borders'
overview: Make the desktop Workflows canvas work like a node editor. Nodes get 1px borders with the accent when selected. Right-clicking the canvas or a node opens menus built on the app's one context menu. Wires are dragged from one pin to another. A Run button starts the workflow and shows running, done or failed. Every icon comes from the Carbon icon kit, and the kit gains the icons it was missing.
created_at: 2026-12-05T20:38:18Z
author: bf79bd101a850e8d17fa6468ad2237c06cec97c040337663342a6102d02bb5a8
model: claude/claude-opus-5-5
machine: aura-rus487-bf79
todos:
- id: coord
  content: Read RUS472's reply; if its menu reshapes ContextMenu/MenuTarget, rebase onto its branch
  status: pending
- id: icons
  content: Add Ignition, InProgress, Succeeded, Failed, Pending, Idle, Pin, WireEnd to the Carbon kit (script, carbon.rs, NOTICE, tests) and RunStatus::icon
  status: pending
- id: editor
  content: 'Editor: Hit::InPort, Connect target tracking, pin-to-pin release, actions.rs (add/duplicate/disconnect/remove) with tests'
  status: pending
- id: menus
  content: Canvas, node and edge right-click menus on the shared context menu (app/workflow/menu.rs) with tests
  status: pending
- id: runbar
  content: 'Run bar: Play/Stop button and status via Button/IconView, RunNow/CancelRun, core_sync feedback, tests'
  status: pending
- id: desktop
  content: 'Desktop canvas: split workflow.rs, 1px borders with accent selection, kit icons for marks, status, pins and arrowhead, tests'
  status: pending
- id: shell-tests
  content: 'Desktop Shell tests: right-click on canvas and node opens the menus'
  status: pending
- id: docs
  content: Update design-system.md, workflows.md and add the changelog.d entry
  status: pending
- id: gates
  content: fmt, clippy -D warnings, tests, check_file_size.sh, then git_ship
  status: pending
---

# Workflows canvas: menus, pins, play, borders

Make the desktop Workflows canvas work like a node editor. Nodes get 1px borders with the accent when selected. Right-clicking the canvas or a node opens menus built on the app's one context menu. Wires are dragged from one pin to another. A Run button starts the workflow and shows running, done or failed. Every icon comes from the Carbon icon kit, and the kit gains the icons it was missing.

## Todos

- [ ] Read RUS472's reply; if its menu reshapes ContextMenu/MenuTarget, rebase onto its branch
- [ ] Add Ignition, InProgress, Succeeded, Failed, Pending, Idle, Pin, WireEnd to the Carbon kit (script, carbon.rs, NOTICE, tests) and RunStatus::icon
- [ ] Editor: Hit::InPort, Connect target tracking, pin-to-pin release, actions.rs (add/duplicate/disconnect/remove) with tests
- [ ] Canvas, node and edge right-click menus on the shared context menu (app/workflow/menu.rs) with tests
- [ ] Run bar: Play/Stop button and status via Button/IconView, RunNow/CancelRun, core_sync feedback, tests
- [ ] Desktop canvas: split workflow.rs, 1px borders with accent selection, kit icons for marks, status, pins and arrowhead, tests
- [ ] Desktop Shell tests: right-click on canvas and node opens the menus
- [ ] Update design-system.md, workflows.md and add the changelog.d entry
- [ ] fmt, clippy -D warnings, tests, check_file_size.sh, then git_ship

<!-- end of generated header: edit below -->

## Where things live today

The Workflows canvas has two halves. The app half is in `repos/aura-harness/crates/ui/aura-ui-terminal`:
- `canvas/` holds the graph, index, editor and routes.
- `app/workflow/` holds the open workflow, pointer, keys and core sync.
- `renderer/workflow.rs` draws the canvas body and the right panel.

The desktop half is `crates/surface/aura-desktop/src/canvas/workflow.rs`. It draws the nodes and wires in pixels wherever the terminal UI left the canvas cells blank (`HostedWorkflow::clip`). Overlays drawn into the grid, such as menus and buttons, therefore stay on top of the canvas.

Most of the editing already exists. A press on a node's out-port starts `Gesture::Connect`, the desktop draws a loose wire, and a release on a node connects it. The backend also exists: `WorkflowRequest::RunNow` and `CancelRun` are handled in `aura-app` (`event_loop/workflows/requests.rs`), and `RunChanged` and `StepChanged` stream live. `App::run_open_workflow` sends RunNow, but nothing on screen calls it. Running needs no new backend.

The app already has one shared right-click menu: `app/context_menu` (`ContextMenu`, `MenuTarget`, `MenuItem`, `SubmenuEntry`), drawn by `components::menu`. The text menu (Cut, Copy, Paste) is already one of its targets. I messaged RUS472 to learn the state and branch of its reusable menu. Until it answers, the canvas menus are new `MenuTarget` variants of this one menu, so there is still only one menu. If RUS472's branch reshapes these types, I rebase onto it rather than fork.

The right panel (`renderer/workflow.rs` panel functions and `workflow_panel_mouse`) belongs to another member and stays untouched. My state goes into new files and one new field of `OpenWorkflow`, to keep conflicts small.

## Icon kit additions

The kit is `aura_ui::icon::Icon` (Carbon outlines from `scripts/gen_carbon_icons.mjs`, listed in `assets/carbon/NOTICE.md`). I checked each icon below on jsDelivr: each is a plain path or circle, which the script accepts. They are appended after `Branch`, so no codepoint already handed out moves.

| Icon | Carbon | Used for | Terminal fallback |
|---|---|---|---|
| `Ignition` | `flash` | the ignition node's mark | ⚡ (two columns, so hosted gets a trailing space) |
| `InProgress` | `in-progress` | running | ◐ |
| `Succeeded` | `checkmark--outline` | done | ✔ |
| `Failed` | `misuse--outline` | failed | ✗ |
| `Pending` | `pending` | a step waiting | ⋯ |
| `Idle` | `circle-dash` | never run, or cancelled | ○ |
| `Pin` | `dot-mark` | a node's in and out pins | ● |
| `WireEnd` | `caret--right` | a wire's arrowhead | ▸ |

Existing kit icons are reused where they fit:
- `Play` and `Stop` for the Run and Stop buttons.
- `Agent` for the agent node's mark.
- `Cloud` and `Laptop` for where an agent node runs.

`RunStatus` gets an `icon()` method. The desktop canvas stamps every icon with `shapes::icon::icon_in`, and the grid draws the run bar's icons through `IconView` and `Button`. The ad-hoc ⚡, ◆, ☁, StatusDot glyphs and the hand-drawn arrowhead all go from the canvas. The terminal canvas (`canvas/term.rs`) switches to the same icons' fallbacks. Menu rows have no icons in the shared menu component, so no icon is needed there.

## Pins and wiring

- `Hit` gains `InPort(usize)`: the cell on a node's left border at its middle row, where edges enter. `Port` stays the out-pin on the right border.
- `Gesture::Connect` gains `target: Option<usize>`. During a drag it is set to the node under the pointer only when the pointer is on that node's in-pin and `Graph::check_edge` accepts the edge.
- On release, the edge is made only when `target` is set. A drop on a node body, on empty canvas, into the ignition, onto the same node, a duplicate, or a drop that would close a cycle does nothing: no edit and no `refused` notice.
- The desktop draws every pin as `Icon::Pin`: muted at rest, the accent on the drag's source pin and on a valid target under the pointer. While dragging, the wire is drawn in the accent from the out-pin to the pointer's cell. When a target is set, it snaps to that target's route.

## Node borders

In `aura-desktop`'s workflow pen, the node frame is always 1 px, whatever the zoom. The rest border is the design system's `card_border` (`faint`), the fill is `card_fill`, and hover is `muted`. The selected node's border is the accent (`Colors::primary`, the palette accent). The ignition loses its doubled success ring; its `Ignition` mark is enough to tell it apart. `Colors` gains `card_fill` and `card_border` from `aura_ui_terminal::design`.

## Right-click menus

`workflow_mouse` steps aside while a context menu is open, so the menu takes its clicks. A right press on the canvas is handled in a new file, `app/workflow/menu.rs`, and selects what it is on:

- **Empty canvas**, `MenuTarget::Canvas { at }`, where `at` is the canvas cell clicked. It has one item, "Add agent", with a submenu (`SubmenuEntry::Definition`) of the permanent agents a node can be. These come from `WorkflowDetail::definitions`, which the core already sends, and fall back to the app's non-programmed definitions. Picking one adds a cloud agent node with its top-left corner at the clicked cell, selects it and saves. With no agents the item is shown disabled.
- **A node**, `MenuTarget::CanvasNode(id)`. Its items are Edit, Duplicate, Disconnect and Delete:
  - Edit selects the node and shows its settings, the panel's existing `Settings` view through `follow_selection`.
  - Duplicate copies an agent node 2 cells right and one node height plus 1 down, with a fresh id, and selects it. It is not shown on the ignition.
  - Disconnect removes every edge in or out. It is disabled when there are none.
  - Delete removes the node. It is disabled on the ignition.
- **A wire**, `MenuTarget::CanvasEdge { from, to }`. Delete removes it.

The labels "Add agent", "Edit", "Disconnect" and "Delete" (no ellipsis, since nothing asks first) go in `menu_label`, keyed on the target. The new editor operations go in `canvas/actions.rs` as `impl Editor`: `add_agent_at`, `duplicate`, `disconnect_node`, `remove_node`, `remove_edge`, and `Graph::fresh_id`, which makes readable ids like `reviewer` then `reviewer-2`. Each one goes through `Editor::edit`, so `save_workflow_edits` sends the core a `SaveGraph` as other edits do.

## Run button and its feedback

`renderer/workflow_run_bar.rs` (new) draws a bar on the canvas's top row, right-aligned, over the hosted cells, so the desktop shows it as an overlay:
- The status: the `RunStatus` icon and a word in its color. "Starting…" is muted, "Running" is the accent, "Succeeded" is success, "Failed" is error and "Cancelled" is muted.
- Then a Small `Button`: `IconLabel(Play, "Run")`, or `IconLabel(Stop, "Stop")` while the newest run is running. The button uses its hover style.

The workflow notice, still drawn at the left of the row, is cut short so it doesn't run under the bar.

`app/workflow/run_bar.rs` (new) holds `RunBar` in the one new `OpenWorkflow` field `run_bar`: the button's cells, its hover, and the start state (none, requested or refused).
- A click on Run sends RunNow (`run_open_workflow`) and shows "Starting…".
- A click on Stop sends `CancelRun` for the running run.
- In `core_sync.rs`, the run we asked for arriving in `RunChanged` clears "Starting…" and sets `selected_run` to 0. Its node statuses then show live on the canvas from `StepChanged`.
- `ActionFailed` while starting shows "Failed", and the core's message is the notice, which is how a "can't run yet" graph problem reaches the user.

## Tests

- In `aura-ui` `icon/tests.rs`: the appended icons' codepoints, widths, Carbon names, non-empty outlines and NOTICE entries.
- In `aura-ui-terminal` `canvas/tests.rs` and a new `canvas/actions_tests.rs`:
  - in-pin hits;
  - pin-to-pin connect;
  - each invalid drop leaves the graph unchanged with no edits;
  - `target` tracking during a drag;
  - add, duplicate, disconnect and remove.
- In `app/workflow/menu_tests.rs` (new): each right-click menu's items and disabled items, and each pick's result. Picks that change the graph are also checked for the `SaveGraph` event.
- In `app/workflow/run_bar_tests.rs` (new):
  - the bar draws the Play button and its label;
  - a click sends RunNow;
  - "Starting…" then "Running" with Stop, and Stop sends `CancelRun`;
  - "Succeeded", and "Failed" on `ActionFailed`.
- In `aura-desktop` `canvas/workflow/tests.rs`:
  - every border quad is 1 px at zoom 1 and 2;
  - the selected border is the accent;
  - pins are icon mask quads at the port cells;
  - the drag wire is in the accent.
- In `shell/pointer/tests/workflow_menus.rs`, through the real `Shell`: right-click on empty canvas shows "Add agent", and on a node shows "Duplicate".

## Files kept under 500 lines

- `aura-desktop` `canvas/workflow.rs` becomes `canvas/workflow/mod.rs`, `node.rs` (frame, labels, pins) and `tests.rs`.
- `context_menu/mod.rs` (451 lines) only gains variants; the logic lives in `app/workflow/menu.rs`.

## Docs and changelog

- `docs/design-system.md`: the Canvas entry gains the workflow canvas's borders, pins, menus and run bar.
- `docs/workflows.md`: the canvas section.
- The new icons go in the NOTICE.
- The changelog entry is `repos/aura-harness/changelog.d/workflows-canvas-menus-pins-play-borders-rus487.md`.

## Decisions

- **Node types in the add menu**: the only node a graph can gain is an agent step (there is exactly one ignition), so "node types" means the permanent agents, listed in the "Add agent" submenu. A new node runs in the cloud, the core's default, and its placement is changed in its settings.
- **Pin to pin only**: a drop on a node's body no longer connects. It used to, but the task says pin to pin, and invalid drops do nothing. Wires start from the out-pin only; dragging from an in-pin moves the node as before.
- **Edit**: it opens the node's settings in the right panel's existing Settings view. Fields can't be edited yet, since that is the panel's work, and I don't touch it.
- **Invalid drops say nothing**: there is no notice, as asked.
- **Right panel StatusDots**: the run history in the right panel still uses StatusDot glyphs. That panel is the other member's, so I'll tell COO2 rather than change it.

## Gates

Run from `repos/aura-harness`:
- `cargo fmt --all`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-ui -p aura-ui-terminal -p aura-desktop`
- `bash scripts/check_file_size.sh`

Then ship with `git_ship`.
