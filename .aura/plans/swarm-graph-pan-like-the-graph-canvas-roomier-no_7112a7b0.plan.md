---
name: 'SWARM Graph: pan like the GRAPH canvas, roomier nodes'
overview: Make the channel's SWARM Graph pan through the same code as the GRAPH tab's canvas (free pan, shared wheel rule, the window's pixel drag and touchpad path). Lay nodes out wider, with one piece of information per line, wrapped instead of cut off. Use the list rows' icon column so icons have the same room before the text.
created_at: 2026-12-06T03:26:36Z
author: 60e8e2397c4ea6384fd9e731505d225385c292cf496daf5478e283e9751207b7
model: claude/claude-opus-5-5
machine: aura-rus559-60e8
todos:
- id: start
  content: Start a fresh task branch with git_start_task
  status: pending
- id: pan-shared
  content: Share the wheel rule and cell_runs in canvas/viewport.rs; use them in flow and SWARM
  status: pending
- id: pan-free
  content: Free (detached) pan with home view and a signed Pen origin for the SWARM Graph
  status: pending
- id: pointer-canvas
  content: Graph clip after the frame, App::pointer_canvas, pan/click dispatch, open_swarm_slot
  status: pending
- id: desktop-pointer
  content: Desktop pointer code reads pointer_canvas so the Graph drags and scrolls like GRAPH
  status: pending
- id: icons
  content: Icon column (ICON_COLUMNS + ICON_GAP, ICON_MARK) for titles and slot icons
  status: pending
- id: text-layout
  content: text.rs measure/wrap and GraphLayout sized from text with variable slot rows
  status: pending
- id: slot-render
  content: Draw slots one fact per line in renderer/swarm/slot.rs; hint always shown
  status: pending
- id: tests
  content: TUI pan, layout, text, icon tests; desktop drag/wheel/click tests; regenerate goldens
  status: pending
- id: ship
  content: Changelog, fmt, clippy -D warnings, tests, file-size check, git_ship
  status: pending
---

# SWARM Graph: pan like the GRAPH canvas, roomier nodes

Make the channel's SWARM Graph pan through the same code as the GRAPH tab's canvas (free pan, shared wheel rule, the window's pixel drag and touchpad path). Lay nodes out wider, with one piece of information per line, wrapped instead of cut off. Use the list rows' icon column so icons have the same room before the text.

## Todos

- [ ] Start a fresh task branch with git_start_task
- [ ] Share the wheel rule and cell_runs in canvas/viewport.rs; use them in flow and SWARM
- [ ] Free (detached) pan with home view and a signed Pen origin for the SWARM Graph
- [ ] Graph clip after the frame, App::pointer_canvas, pan/click dispatch, open_swarm_slot
- [ ] Desktop pointer code reads pointer_canvas so the Graph drags and scrolls like GRAPH
- [ ] Icon column (ICON_COLUMNS + ICON_GAP, ICON_MARK) for titles and slot icons
- [ ] text.rs measure/wrap and GraphLayout sized from text with variable slot rows
- [ ] Draw slots one fact per line in renderer/swarm/slot.rs; hint always shown
- [ ] TUI pan, layout, text, icon tests; desktop drag/wheel/click tests; regenerate goldens
- [ ] Changelog, fmt, clippy -D warnings, tests, file-size check, git_ship

<!-- end of generated header: edit below -->

## What the Graph is today and why panning feels broken

The channel's Graph is the `Graph` view of the chat panel's SWARM tab (`SwarmView::Graph`). It is built in `crates/ui/aura-ui-terminal/src/app/swarm/graph/` (model, pipeline, layout, route) and drawn by `renderer/swarm/graph.rs`. That renderer writes into the grid, so a terminal and the desktop show the same cells. The graph the user is happy with is the GRAPH tab's flow canvas. It uses the same `Viewport` (`canvas/viewport.rs`), but on the desktop the window draws it as a hosted canvas and moves it through `shell/pointer/canvas.rs`. The screenshot upload is not in the workspace, so this plan works from the code and the user's description.

I found three causes for the pan bug:

- **The view is clamped and the layout is squeezed to fit.** `GraphState::pan_by` and `place` call `Viewport::clamp_pan` on every pan and every frame. `GraphLayout::new` also shrinks boxes to fit the panel width (`box_width`, down to 24 columns). So when the graph fits, a drag or the wheel does nothing, and sideways panning almost never happens. The GRAPH canvas pans freely ("or off it any distance") once the user moves it (`FlowState::pan_by`, `detached`).
- **On the desktop the window never treats the Graph as a canvas.** `App::hosted_canvas()` only returns the flow. For the SWARM Graph, `Shell::wheel` turns the wheel into whole `ScrollUp`/`ScrollDown` events. Sideways touchpad and tilt movement is dropped. Each event pans 3 rows on top of the touchpad gain of 6, so a touchpad pans about 18 times the finger's travel. The GRAPH canvas goes through `wheel_canvas`, which uses pixel deltas on both axes.
- **A press on a slot opens it at once.** Slots fill most of each box, so a drag starting there never pans. On the GRAPH canvas the window pans from anywhere and only clicks on a release that did not move.

## Phase 1: one pan path for both canvases

All of this is in `aura-ui-terminal`, except the last item, which is in `aura-desktop`.

- `canvas/viewport.rs` gets the single wheel rule: `WHEEL_COLUMNS` (8, moved from `app/flow/mod.rs`) and `wheel_pan(kind, sideways, rows) -> Option<(f32, f32)>`. `App::scroll_flow` (canvas mode) and `App::wheel_swarm` (Graph) both call it. The SWARM Graph then pans 3 rows a notch and 8 columns sideways, as GRAPH does (it panned 4 columns before).
- The rect-run merging inside `take_marks` becomes a helper, `cell_runs(area, keep)`. `take_marks` uses it, and so does the Graph's clip below.
- `app/swarm/graph/mod.rs` (`GraphState`) gets a `detached` flag, as in `FlowState`. Until the user pans, `place` keeps the view at home: top of the graph, centred across it when it is wider than the panel. Any pan (wheel, drag, PageUp and PageDown through `SwarmState::scroll_by`) detaches the view and goes through `Viewport::pan_by` without clamping. Opening the Graph view or the SWARM tab again brings the view home.
- `place` returns a signed origin, and `renderer/swarm/pen.rs` (`Pen.origin`) becomes `(i32, i32)`, so the view can sit left of or above the graph.
- **The Graph becomes a canvas the window works.** After drawing, `render_graph` keeps a copy of its area's cells. In `renderer/mod.rs`, next to `take_canvas_marks`, `GraphState::take_clip` compares that copy with the final buffer. The cells nothing was drawn over become the Graph's clip. A modal, menu or selection over the graph is therefore left out, as it is for the flow.
- `app/hosted_canvas.rs` gets `App::pointer_canvas()`. It returns the hosted flow, else the SWARM Graph (its area, its clip, its whole-cell pan, zoom 1). `pan_canvas` and `click_canvas_at` dispatch to whichever is on screen. `click_canvas_at` on the Graph finds the slot at that canvas point and runs the same action as a click (shared `open_swarm_slot`). `zoom_canvas` and `hover_canvas_at` stay flow-only. The Graph's hover still comes from the grid's move events.
- In `aura-desktop`, `shell/pointer/canvas.rs` and `pointer/mod.rs` (`drag_canvas`, `button_down`, `wheel_canvas`, `canvas_offset`) read `pointer_canvas()` instead of `hosted_canvas()`. The Graph then gets the same press slop, pixel drag, click on release, and wheel and touchpad pan on both axes as the GRAPH canvas. There is still one copy of that code. `hosted_canvas()` stays flow-only for drawing, so the existing desktop tests asserting "drawn on the grid" still hold.
- A real terminal keeps its cell path (`click_swarm`, `drag_swarm`, `release_swarm`), as the flow's terminal path does, now with the free pan and the shared wheel rule.

## Phase 2: icon spacing

Every icon in the Graph gets the list rows' icon column: `ICON_COLUMNS` (2) wide, then `ICON_GAP` (1). This is the column the SWARM List, MEMBERS and the workflow nodes use (`design.rs`).

- The title is `╭─ `, then the icon padded to the icon column, the gap, the name, `· status` and ` ─╮`. Today the desktop's one-cell icon character (laptop, cloud, branch) sits one blank from the name, and the window draws that icon across two cells, so it touches the text.
- Slot dots and spinners are built as `StatusIcon::new(glyph, color).hosted(app.host_icons())`. A one-column glyph carries `ICON_MARK` and the desktop centres it across the column, exactly as list rows do. The text starts at the name column after it.

## Phase 3: roomier nodes, one fact per line

The layout measures the text instead of fitting the panel. Slot text needs the app and the theme for agents, so the renderer measures and the layout stays pure.

- A new module, `app/swarm/graph/text.rs` (pure), holds:
  - `BoxText { title, slots }` and `SlotText { indent, head, status, detail }` (column counts and the detail string).
  - `slot_detail(slot, node_line)`, which builds `← CODE · …` from the model, takes agent lines from a closure, and drops a detail that only repeats the status word (`Idle` next to `idle`).
  - `wrap(text, width, most_rows)`, which wraps at spaces, breaks words longer than the line, and ends a cut last row in `…`.
  - `measure(graph, node_line)`.
- `GraphLayout::new(graph, &texts, width)`:
  - All boxes share one width, so the routes stay as they are: the widest title, first row or detail line, between `MIN_BOX_W` 36 and `MAX_BOX_W` 64, whatever the panel's width. The graph overflows and pans instead of cutting text.
  - Each slot's height is one head row, one status row when it has a status word, and its wrapped detail rows (at most 4).
  - A blank row separates slots in a box. A box is its frame plus its slots.
  - Layers keep their order and centring, and the lane rows go under each layer's tallest box. So wires still leave the bottom border and arrows land on the row above the child.
  - `SLOT_ROWS` goes. `GraphState::rebuild` splits into building the graph and laying it out.
- Each slot is drawn in a new file, `renderer/swarm/slot.rs`, to keep `graph.rs` under 500 lines:

```text
╭─ 💻  this computer · ready ──────────────────╮
│ ●  CO  coordinator                           │
│    idle                                      │
│                                              │
│   ⠋  R1  rust-engineer                       │
│      working                                 │
│      ← LE · Footer · building 2/5            │
╰──────────────────────────────────────────────╯
```

- The rows are:
  - Row one: the icon column, then the code and role.
  - Row two: the state word in its colour (`working`, `not shipped`, `open`, `testing`, `3m ago`).
  - Then the detail (`← from · task`, the merge's progress, the queue state, why `main` is broken), wrapped in full.
- Branch slots in the runner and leaves name their branch on row one, so a branch name shows in full up to the widest box. The hover fill covers only the slot's own rows.
- `strip.rs` shows `drag or scroll to pan` whenever the Graph is shown, because it always pans now. `overflows` goes away if nothing else uses it.

## Tests

- `canvas/viewport/tests.rs` gets a table test for `wheel_pan`. The flow tests must still pass with the shared rule.
- `app/swarm/graph/tests/app.rs`:
  - The wheel pans 3 rows and Shift 8 columns even when the graph fits.
  - A drag pans past the top left and the boxes move on screen by the drag.
  - Reopening Graph brings it home.
  - A press on a slot still opens it in a terminal.
  - `pointer_canvas()` is the Graph with a clip that leaves out an entry modal drawn over it.
  - `pan_canvas` and `click_canvas_at` work it.
- `app/swarm/graph/tests/layout.rs` (updated to the new signature) and a new `tests/text.rs`:
  - Box width follows the text within its bounds, not the panel.
  - Slot heights add up to each box, and slots never overlap and stay inside their box.
  - Boxes of a layer never overlap, the existing wire invariants still hold, and the cases for `wrap` are covered.
- `renderer/tests/swarm_graph.rs`:
  - The graph area of the standard and pipeline screens has no `…`.
  - With host icons, the title's name starts `ICON_COLUMNS + ICON_GAP` after its icon.
  - A slot's dot carries `ICON_MARK` and its code is 3 columns after it.
  - The goldens are rewritten with `AURA_UPDATE_GOLDENS=1` and checked by eye.
- `aura-desktop`: a new `shell/pointer/tests/swarm_graph.rs`, reusing `swarm_stage` from `shell/snapshot/swarm.rs`:
  - A pixel drag on the Graph pans it by those cells and opens nothing.
  - A notch and a sideways touchpad swipe pan it on each axis by the same amounts as GRAPH.
  - A press and release on `W1`'s slot opens its chat.

## Decisions

- The Graph stays drawn on the grid, so it pans a whole cell at a time and does not zoom. It uses the same gestures and code as GRAPH. Moving it to a window-drawn canvas (smooth sub-cell pan and zoom) would mean a desktop painter for its boxes, so it is left as a follow-up.
- Panning is free once the user moves the view, as on GRAPH. Opening the Graph again brings it home, since it has no minimap.
- All boxes share one width, set by the widest content and capped at 64 columns, so wires keep their simple routes. A title longer than that is the only text still cut with `…`.
- Detail lines wrap to at most 4 rows.

## Shipping

Work on a fresh branch from `git_start_task`. Add a changelog entry in `repos/aura-harness/changelog.d/<branch suffix>.md`. Run `cargo fmt`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, the two crates' tests and `bash scripts/check_file_size.sh` from `repos/aura-harness`, then `git_ship`.
