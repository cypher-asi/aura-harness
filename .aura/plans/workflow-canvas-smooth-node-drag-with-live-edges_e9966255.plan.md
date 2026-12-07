---
name: 'Workflow canvas: smooth node drag with live edges and snap guides'
overview: Make a dragged workflow node follow the pointer to the pixel in the desktop app (cell by cell in the terminal), re-route its edges live on every move through an incremental index update, and snap it to other nodes' edges and centres with guide lines and a fixed on-screen tolerance.
created_at: 2026-12-06T02:32:46Z
author: d77d683cf243fbedd847ff08a4adadb4aff5b3ec13e34d1870e390b272610f1e
model: claude/claude-opus-5-5
machine: aura-rus549-d77d
todos:
- id: base
  content: Start task branch and merge RUS539's branch into it
  status: pending
- id: route
  content: Add Frame, corners() and half_cells in route.rs; build route() on them; add View::canvas_point
  status: pending
- id: index
  content: 'Index: record edge ends and node edges, add move_node incremental update'
  status: pending
- id: snap
  content: 'Add canvas/snap.rs: SNAP_REACH, Guide, snap() with documented design'
  status: pending
- id: editor
  content: Gesture::Move float fields; editor/drag.rs with grab, drag_node_to, live index move, edge_corners; edit() reapplies live move
  status: pending
- id: term
  content: 'term.rs: draw nodes at live rects, drop ghost, draw guides'
  status: pending
- id: app-api
  content: App::drag_workflow_node in app/workflow/input.rs
  status: pending
- id: desktop
  content: 'Desktop: card at pos, edges via edge_corners, guides.rs, remove WorkflowCanvas::pointer, shell/pointer/workflow.rs hooks'
  status: pending
- id: tests
  content: Unit, app-level and desktop tests for live re-route, snapping at zooms, tolerance, large graph
  status: pending
- id: checks
  content: fmt, clippy -D warnings, tests, check_file_size.sh; changelog entry
  status: pending
- id: ship
  content: Tell RUS531 the touched desktop files and git_ship
  status: pending
---

# Workflow canvas: smooth node drag with live edges and snap guides

Make a dragged workflow node follow the pointer to the pixel in the desktop app (cell by cell in the terminal), re-route its edges live on every move through an incremental index update, and snap it to other nodes' edges and centres with guide lines and a fixed on-screen tolerance.

## Todos

- [ ] Start task branch and merge RUS539's branch into it
- [ ] Add Frame, corners() and half_cells in route.rs; build route() on them; add View::canvas_point
- [ ] Index: record edge ends and node edges, add move_node incremental update
- [ ] Add canvas/snap.rs: SNAP_REACH, Guide, snap() with documented design
- [ ] Gesture::Move float fields; editor/drag.rs with grab, drag_node_to, live index move, edge_corners; edit() reapplies live move
- [ ] term.rs: draw nodes at live rects, drop ghost, draw guides
- [ ] App::drag_workflow_node in app/workflow/input.rs
- [ ] Desktop: card at pos, edges via edge_corners, guides.rs, remove WorkflowCanvas::pointer, shell/pointer/workflow.rs hooks
- [ ] Unit, app-level and desktop tests for live re-route, snapping at zooms, tolerance, large graph
- [ ] fmt, clippy -D warnings, tests, check_file_size.sh; changelog entry
- [ ] Tell RUS531 the touched desktop files and git_ship

<!-- end of generated header: edit below -->

## Where this starts

RUS539's branch `aura/workflow-app-bigger-edge-hit-area-2-rus539` has not landed on main yet, and it splits `canvas/editor.rs` into `editor/mod.rs` and `editor/pointer.rs` and adds `pick.rs`. I will merge that branch into mine first (`git merge origin/aura/workflow-app-bigger-edge-hit-area-2-rus539`) and build on top of it. `git_ship` pulls main later, so if it lands first the merge is a no-op.

All paths below are under `repos/aura-harness/crates/`.

## Why it stutters today (checked against the code)

I read the code to check each cause RUS539 suggested, and all three hold:

- `Index` is rebuilt only in `Editor::edit`. While a node is held, `Gesture::Move` changes only its ghost `at`. Both front ends draw edges from `index.route`, so they stay at the old place until the drop. `nodes_in(visible)` also uses the old rect. The terminal draws the node at its old place plus a ghost.
- `Shell::point_grid` calls `send_mouse` only when the grid cell changes, and nothing else sets `dirty` for the workflow canvas. So the desktop redraws only on a new cell, even though `Pen::node` places the card at the pointer's pixel.
- `Gesture::Move` keeps whole canvas cells and a `grip` in whole cells, clamped at the card's edge, so a near-miss grab jumps.

## Design

**One float position, owned by the editor.** `Gesture::Move` becomes `{ index, grip: (f32, f32), pos: (f32, f32), at: (u16, u16), guides: Vec<Guide>, precise: bool }`:

- `grip` is the pointer's canvas offset from the card's corner. It is not clamped, so a near-miss grab never jumps.
- `pos` is the card's corner as drawn: fractional and snapped.
- `at` is where the card drops: `pos` rounded and kept at 0 or more.

Whole-cell events (`press`, `drag`) use the middle of the cell. The new `Editor::drag_node_to((f32, f32))` takes the pointer in fractional screen cells. On the first precise point of a gesture it sets `grip` again from where the card already is, so the card never twitches. After that, whole-cell `drag` events are ignored for this gesture. `View::canvas_point((f32, f32))` is the float version of `canvas_at`.

**Live index, updated in place.** `Index::new` also records each edge's end nodes and each node's edges. The new `Index::move_node(node, at)` does the following:

- It takes the node out of its old buckets and puts it in the new ones.
- It routes only that node's edges again and buckets them again.
- It grows `bounds` to include the new place.

The cost is the node's buckets plus its edges' routes, not the graph. Each drag step calls it with `at`. On release, `Edit::MoveNode` rebuilds the index once, as it does today, so the final routes come from the same `route()` on the same rects as the last live ones. `Editor::edit` applies the live move again after a rebuild, so a core edit that arrives mid-drag doesn't snap the card back.

**One route function for whole and fractional cells.** `route.rs` gets `Frame`, a rect in f32, and `corners(from: Frame, to: Frame) -> Vec<(f32, f32)>`. The existing `route()` becomes `corners` on whole-cell frames converted back to `u16`, so there is one geometry for both. Integer halving becomes `half_cells(d)`, which equals `floor(d / 2)` at whole numbers and moves linearly in between. Because of this the middle bend glides instead of jumping, and a drawn route at a whole position equals the indexed route exactly. `Editor::edge_corners(edge)` returns the corners of an edge as drawn. An edge of the held node gets `corners` from `pos`, and any other edge gets its index route.

**Snapping (`canvas/snap.rs`, design recorded in its module docs):**

- Each card has three lines per axis: start (left or top), centre and end (right or bottom).
- The pairs that snap are edge to edge (start/start, start/end, end/start, end/end) and centre to centre. Nodes sit on whole cells and are all `NODE_W` x `NODE_H`, so these pairs always give whole-cell positions, and a snapped drop lands exactly where it was drawn. Centre-to-edge pairs would give half cells, so they are left out.
- `SNAP_REACH = 0.5` rows on screen, with a column worth half a row, the same units as `pick.rs`. That is one column across and half a row down at every zoom. In canvas cells it is `reach / zoom` per axis.
- On each axis the nearest line within reach wins. On a tie, the lower node index wins, so the result is deterministic.
- Candidates are the other nodes in view (`index.nodes_in(view.visible())`), so the cost follows what is on screen.
- After snapping, a `Guide { vertical, line, cell, from, to }` is made for each line the card now shares with another card. It runs across the card and every card on that line. When a centre line matches, only the centre guide is kept on that axis, because equal-sized cards would otherwise draw three lines.
- There are no guides and no snap outside the reach, and there are no spacing guides (left for later).

## Drawing

- **Terminal (`canvas/term.rs`):** nodes are drawn at their live `index.rect`, the ghost arm of `draw_gesture` goes, and the edges come from the live index. Guides are drawn in the accent as dotted box lines (`┊` and `┈`) along `cell`, after the edges and before the nodes, so the cards cover them.
- **Desktop (`aura-desktop/src/canvas/workflow/`):**
  - `Pen::node` draws the held card at `pos`.
  - `Pen::edge` draws `editor.edge_corners(edge)`, and `wire`, `path` and `head` take f32 corners. `loose_edge` converts its route.
  - A new `guides.rs` draws each guide as a line one `line()` wide in the accent, in `under`, after the edges.
  - `WorkflowCanvas::pointer` is no longer needed and is removed, with its argument in `shell/refresh.rs`.
- **Desktop input:** a new `shell/pointer/workflow.rs` adds `Shell::drag_workflow_node(in_grid)`. It turns the pixel into fractional grid cells (`metrics.origin` and `cell`) and calls the new `App::drag_workflow_node((f32, f32)) -> bool` in `aura-ui-terminal/src/app/workflow/input.rs`, which only acts during a `Gesture::Move`. On true it sets `dirty`. It is hooked in `point_grid` before the cell check, while the left button is down, and in `button` right after the press is sent. Those are two lines in the shared `shell/pointer/mod.rs`.

## Tests

- **Unit tests, `aura-ui-terminal/src/canvas/drag_tests.rs` (new):**
  - A node's edges re-route on every drag step, and the live route equals the route after the drop.
  - `Index::move_node` gives the same answers as `Index::new` on the moved graph.
  - `corners` at whole positions equals `route`.
  - Snapping works to the left, right and centre lines and to top-to-bottom stacking at zooms 0.25, 0.5, 1 and 2, with the right guides.
  - Nothing snaps one step outside the reach at each of those zooms.
  - A large-graph test drags across a 20,000-node graph and checks that 200 drag steps cost less than a few full `Index::new` rebuilds (the cheapest of several runs, with a generous ratio).
  - The existing `a_node_dragged_by_the_pointer_lands_where_it_is_let_go` gets the new pattern.
- **Through the app, `aura-ui-terminal/tests/it/workflow_drag.rs`:** a node is dragged through `App::handle_mouse`. Its edge follows live, it snaps with a guide while held, and its drop matches. Another test checks that `drag_workflow_node` moves the card by a fraction of a cell and ignores whole-cell drags after that.
- **Desktop:**
  - The new `canvas/workflow/drag_tests.rs` checks that the held card and its edge's end are drawn at the fractional position, and that a guide quad appears while snapped.
  - The new `shell/pointer/tests/workflow_drag.rs` checks that a move of a few pixels within one cell moves the card and asks for a frame.

## Finishing

- Run `cargo fmt`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop` from `repos/aura-harness`, and `bash scripts/check_file_size.sh`.
- Add `repos/aura-harness/changelog.d/workflow-app-smooth-node-drag-snap-guide-rus549.md`.
- Tell RUS531 which desktop files I touched: `shell/pointer/mod.rs`, the new `shell/pointer/workflow.rs`, `shell/refresh.rs`, `canvas/workflow/{mod.rs,node.rs}` and the new `canvas/workflow/guides.rs`.
- Then `git_ship`.

## Risks

- `Gesture::Move`'s fields change, and only `term.rs`, `node.rs` and the tests match on it.
- If RUS539's branch changes before it lands, the merge from main at ship time will need a small conflict fix in `editor/pointer.rs`.
