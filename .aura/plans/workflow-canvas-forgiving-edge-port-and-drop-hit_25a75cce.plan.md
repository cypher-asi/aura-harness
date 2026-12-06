---
name: 'Workflow canvas: forgiving edge, port and drop hit areas'
overview: Replace the workflow canvas's exact-cell hit test with a nearest-target picker that measures tolerances in screen cells, so grabbing, hovering and dropping edges is comfortable at any zoom. Add hover feedback, picking up an edge by its end to re-wire it, and tests including a near-miss drag through the app.
created_at: 2026-12-06T02:06:27Z
author: ca1cbb66e46cc47fe2c57757ab7c2496a8cbcb7102b238ce0175b3d97802c300
model: claude/claude-opus-5-5
machine: aura-rus539-ca1c
todos:
- id: notify
  content: git_start_task, tell RUS531 which canvas files are touched (no zui files)
  status: pending
- id: pick
  content: 'Add canvas/pick.rs: screen-space picker, tolerances, in_pins flag on Index'
  status: pending
- id: editor
  content: Split editor into editor/mod.rs + editor/pointer.rs; use pick/drop_target; rewire by edge end; hovered_edge; pick_at for the menu
  status: pending
- id: draw
  content: Hover and drop-target feedback in desktop workflow canvas and terminal term.rs; hide edge being re-wired
  status: pending
- id: tests
  content: tests/it/canvas_pick.rs and tests/it/workflow_drag.rs; fix existing Gesture::Connect patterns
  status: pending
- id: ship
  content: fmt, clippy -D warnings, tests, file-size check, changelog entry, git_ship
  status: pending
---

# Workflow canvas: forgiving edge, port and drop hit areas

Replace the workflow canvas's exact-cell hit test with a nearest-target picker that measures tolerances in screen cells, so grabbing, hovering and dropping edges is comfortable at any zoom. Add hover feedback, picking up an edge by its end to re-wire it, and tests including a near-miss drag through the app.

## Todos

- [ ] git_start_task, tell RUS531 which canvas files are touched (no zui files)
- [ ] Add canvas/pick.rs: screen-space picker, tolerances, in_pins flag on Index
- [ ] Split editor into editor/mod.rs + editor/pointer.rs; use pick/drop_target; rewire by edge end; hovered_edge; pick_at for the menu
- [ ] Hover and drop-target feedback in desktop workflow canvas and terminal term.rs; hide edge being re-wired
- [ ] tests/it/canvas_pick.rs and tests/it/workflow_drag.rs; fix existing Gesture::Connect patterns
- [ ] fmt, clippy -D warnings, tests, file-size check, changelog entry, git_ship

<!-- end of generated header: edit below -->

## How it works today

The workflow app's canvas logic lives in `repos/aura-harness/crates/ui/aura-ui-terminal/src/canvas/`, and both front ends share it. The desktop window (`aura-desktop/src/canvas/workflow/`) only draws. Pointer input reaches the editor as terminal mouse events in whole screen cells (`app/workflow/input.rs` calls `Editor::point/press/drag/release`). The desktop turns pixels into cells before sending them.

Hit-testing is `Index::hit(at)` in `canvas/index.rs`. It maps the pointer's screen cell to one canvas cell and returns whatever is exactly in that cell:

- A pin is a single cell on a node's border.
- An edge is only the cells its route runs through.
- A drop (`Editor::connect_target`) only works on the in-pin cell or the cell just left of it.

Because canvas cells shrink as you zoom out, these targets get smaller on screen. At zoom 0.25 a pin is a quarter of a screen cell. Nothing here uses zui components; the desktop uses zui only to paint icons. The workflow canvas files are also off the zui migration allowlist, since batch 6 already moved them. So the fix belongs in `aura-ui-terminal`'s canvas, not in zui. I'll still tell RUS531 which files I'm touching before I edit them.

## The picker

A new module, `canvas/pick.rs`, adds `impl Index { pick, drop_target }`. It works in screen space: in screen cells from the canvas area's top left, measured from the centre of the pointer's cell. Each candidate goes through `View::screen_of`, so every tolerance is a fixed number of screen cells at any zoom.

Distance is measured in rows, and a column counts as half a row (a cell is about 8.4 by 18 px). That makes a reach roughly round on screen.

These are the tolerances, as public constants:

| Constant | Reach (rows) | On screen at 14 pt |
|---|---|---|
| `EDGE_REACH` | 1.0 (2 columns sideways) | about 18 px each side of the wire |
| `PORT_REACH` | 1.5 (3 columns) | about 25 px round a pin |
| `DROP_PORT_REACH` | 2.5 (5 columns) | about 45 px round an in-pin while dragging a wire |
| `DROP_NODE_REACH` | 1.0 (2 columns) | the node's card plus about 18 px all round |

`pick(view, column, row)` finds what a hover, press or right click is on, in this priority order:

1. The nearest pin within `PORT_REACH`. That's any out-pin, or the in-pin of any node except the ignition, which `Index` now records with a per-node `in_pins` flag. Inside its own node's card, a pin reaches at most a quarter of the card's on-screen width. That keeps the middle of the card free for dragging the node when zoomed far out.
2. A node card under the pointer. The topmost card wins when cards overlap.
3. The nearest edge within `EDGE_REACH`, measured to the route's straight segments through cell centres. On a tie, the later edge wins because it's drawn on top.

`drop_target(view, column, row)` returns the node a wire would end on. It picks the nearest in-pin within `DROP_PORT_REACH`, and otherwise the nearest card within `DROP_NODE_REACH` (distance 0 inside a card). The editor then checks that one node with `Graph::check_edge`. If the graph refuses that edge, nothing lights, so the user sees that the drop won't take. The picker never falls through to a different node the user wasn't aiming at.

Candidates come from the index's buckets around the pointer: `nodes_in` and `edges_in` over a canvas rectangle grown by the reach divided by the zoom. Large graphs stay cheap.

`Index::hit` stays as the exact-cell lookup for existing callers and tests.

## Editor changes

`canvas/editor.rs` becomes `canvas/editor/mod.rs`, holding the state, the edits and the selection. The pointer methods move to `canvas/editor/pointer.rs`: `point`, `press`, `drag`, `release`, `wheel` and the drop logic. This keeps both files under 500 lines and every function under 50.

- `point` and `release` set the hover from `pick`. A new public `Editor::pick_at(column, row)` replaces the private `hit_at`. The right-click menu in `app/workflow/menu.rs` uses it, so a near miss opens the edge or node menu too.
- `press` uses `pick`:
  - On an out-pin it starts a wire, as today.
  - On a card it moves the node.
  - On an edge it selects the edge.
  - On an in-pin that has edges into it, it picks up that edge's end to re-wire it. It takes the selected edge if that one ends there, otherwise the last edge into the node. It selects that edge. An in-pin with no edges into it moves the node, as today.
- `Gesture::Connect` gets a field, `rewires: Option<usize>`, for the edge being re-ended.
- `drag` and `release` use `drop_target` plus `check_edge`. When re-wiring, the edge's own current target also counts as valid, and dropping there changes nothing.
  - A re-wire released on a new target makes two edits, `Disconnect(old)` then `Connect(new)`, and selects the new edge.
  - A drop anywhere else leaves the graph as it was.
- A new `Editor::hovered_edge()` returns the edge under the pointer, or the edge a press on the hovered in-pin would pick up. Both front ends use it for hover feedback.

## Hover feedback and drawing

Line widths and icon sizes stay as they are; only the colours change.

On the desktop, in `aura-desktop/src/canvas/workflow/`:

- `mod.rs`: the hovered edge is drawn in `fg` instead of `muted`. The selected edge keeps the accent. An edge being re-wired is hidden while its loose end is drawn. The `Gesture::Connect` pattern is updated for the new field.
- `node.rs`: the drop target's border lights in the accent along with its in-pin. Hovered pins and cards light as they do today.

In the terminal, in `canvas/term.rs`: the hovered edge is drawn in the foreground colour, and an edge being re-wired is skipped.

## Tests

Following the rules, new tests go in the crate's single test binary, `aura-ui-terminal/tests/it/`, as modules added to `main.rs`.

- `canvas_pick.rs` tests the picker through the public `Index`, `View` and `Editor` API at zoom 0.25, 0.5, 1 and 2:
  - An edge is grabbed one row off its wire and two columns beside a vertical stretch, but not three rows off.
  - An out-pin is grabbed three columns away, but not five.
  - A drop is taken near an in-pin and near a card, and refused when far from both, at every zoom.
  - The middle of a card still moves the node at zoom 0.25.
  - Where targets overlap, a pin beats a nearby edge and a pin beats a card. Of two close edges, the nearer one wins. A refused drop (into the ignition, or a duplicate edge) lights nothing.
- `workflow_drag.rs` is the UI test. It opens a workflow in `App` with the hosted canvas, draws it with a `TestBackend`, then sends mouse events through `App::handle_mouse`. This is the same path the desktop window uses.
  - A move near the ignition's out-pin lights `Port`.
  - A press two columns and one row off the out-pin, then a drag and release three columns and one row off the target's in-pin, makes the edge.
  - A second test picks up that edge by its end with a near miss and drops it near a third node. It checks that the edge moved and the edit list is `Disconnect`, `Connect`.

Existing unit tests in `canvas/tests.rs` and `canvas/actions_tests.rs` only need the new `Gesture::Connect` field (`..`). The desktop tests in `canvas/workflow/tests.rs` should pass unchanged. A run of `cargo test -p aura-desktop canvas::workflow` checks that.

## Shipping

Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` (including `--test it canvas_pick:: workflow_drag::`), `cargo test -p aura-desktop canvas::workflow` and `bash scripts/check_file_size.sh`, all from `repos/aura-harness`. Add `repos/aura-harness/changelog.d/workflow-app-bigger-edge-hit-area-rus539.md` and ship with `git_ship`. No dependencies change.

## For the follow-up on smooth node dragging

The report back to COO2 will name the relevant code:

- Node drag: `Gesture::Move` in `canvas/editor/pointer.rs`, and `Pen::node` in the desktop's `node.rs`, which draws the card under the pixel pointer.
- Edge rendering: `Pen::draw`, `edge`, `wire`, `path` and `loose_edge` in the desktop's `canvas/workflow/mod.rs`, and `term::draw` and `draw_route` in the terminal.
- Hit-testing: `canvas/pick.rs` and `canvas/index.rs`.

It will also name two things that likely cause stutter:

- Edges are drawn from routes cached in `Index`, which is rebuilt only by `Editor::edit`. Connected edges therefore stay put during a drag and jump on release.
- `Shell::point_grid` forwards pointer moves only when the cell changes. Drags inside a cell may not mark the window dirty, so the card may only move cell by cell.
