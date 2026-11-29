---
name: Drag to reorder channels
overview: 'Pull the PROJECTS drag-to-reorder flow into a generic reorder module (app/reorder plus drop-mark widgets in aura-ui-widgets) and put the agents list on it with the same behaviour. Then the CHANNELS list uses it too: drag a channel to a new place, Esc cancels, the list auto-scrolls at its edges, and the order is saved per user in the LastSelection file so it survives restarts. Shipped from aura/channel-reorder-rus206 through a PR.'
todos:
- id: coord
  content: Message FEN6, RUS205, RUS200 with the files and the shared edge_step
  status: pending
- id: module
  content: 'app/reorder: ReorderPress, threshold, block helpers, drop_edge, edge_step, ReorderHit; unit tests'
  status: pending
- id: widgets
  content: Drop-mark widgets moved to aura-ui-widgets components::drop_mark
  status: pending
- id: agents
  content: PROJECTS onto the module, plus Esc cancel and edge auto-scroll; existing drag tests green
  status: pending
- id: channels
  content: 'CHANNELS drag: press/drag/release, open on click only, lit row and drop line, auto-scroll'
  status: pending
- id: persist
  content: Saved channel order in LastSelection, applied in set_channels; restart tests
  status: pending
- id: desktop
  content: Desktop grabbing cursor via list_dragging and pointer drag test
  status: pending
- id: ship
  content: STYLEGUIDE, changelog, fmt/clippy/size/tests, push, PR into the queue, report
  status: pending
---

# Drag to reorder channels

Pull the PROJECTS drag-to-reorder flow into a generic reorder module (app/reorder plus drop-mark widgets in aura-ui-widgets) and put the agents list on it with the same behaviour. Then the CHANNELS list uses it too: drag a channel to a new place, Esc cancels, the list auto-scrolls at its edges, and the order is saved per user in the LastSelection file so it survives restarts. Shipped from aura/channel-reorder-rus206 through a PR.

## Todos

- [ ] Message FEN6, RUS205, RUS200 with the files and the shared edge_step
- [ ] app/reorder: ReorderPress, threshold, block helpers, drop_edge, edge_step, ReorderHit; unit tests
- [ ] Drop-mark widgets moved to aura-ui-widgets components::drop_mark
- [ ] PROJECTS onto the module, plus Esc cancel and edge auto-scroll; existing drag tests green
- [ ] CHANNELS drag: press/drag/release, open on click only, lit row and drop line, auto-scroll
- [ ] Saved channel order in LastSelection, applied in set_channels; restart tests
- [ ] Desktop grabbing cursor via list_dragging and pointer drag test
- [ ] STYLEGUIDE, changelog, fmt/clippy/size/tests, push, PR into the queue, report

<!-- end of generated header: edit below -->

## How the agents flow works today

The flow lives in `app/project_drag.rs` (428 lines), with its drawing in `renderer/agents/drop_marks.rs` and `renderer/agents/projects.rs`.

- **Press:** `mouse.rs` calls `press_project` on a left press in PROJECTS. A press on a project's header waits, and opens or folds on release if the pointer never moved. A press on a top-level agent opens it at once, as a click does. The `+`, agent buttons and fold markers are not handles.
- **Threshold:** a press becomes a drag once the pointer leaves the row it went down on (`moved |= row != press.row`). There is no pixel or time threshold.
- **Drag:** `drag_project(row)` moves the dragged block live, and swaps it with the block under the pointer only once the pointer lands on the block's new place, so blocks don't flicker. `swapped_down` remembers the direction.
- **Drop indicator:** `project_drag_hit()` returns the dragged rows, the target and the drop edge (`drop_edge`). The renderer lights the dragged rows, draws a `▎` rail and marks the edge with `drop_marks`: a `─` rule across a gap row, or an underline on the row above.
- **Save:** on release, `UiEvent::ReorderProjects(order)` or `ReorderAgents { project_id, order }` goes to the session. The session saves it in the agent registry (`handlers.rs`) and sends the list back.
- **Missing pieces:** there is no edge auto-scroll, no Esc cancel and no keyboard reordering. The desktop draws nothing of its own. It only shows the grabbing cursor (`project_dragging()` in `shell/pointer/mod.rs`) and maps the pointer through the list bands (`cell_in_bands`).

Because the agents list has no keyboard reordering, channels get none either, as the brief says. The report will say so.

## The shared module: `app/reorder/`

The module is generic over the list, so WORKFLOWS (RUS205) can use it later.

- `reorder/mod.rs` holds `ReorderPress<K>`, where `K` is the dragged item's key:
  - `row` and `pointer` (screen rows), `moved`, `swapped_down`;
  - `before: Vec<String>`, the order when the drag started, for Esc.

  Its methods:
  - `ReorderPress::new(key, row, before)`;
  - `step(row) -> bool`, which applies the threshold and returns whether the press is now a drag;
  - `is_drag()`;
  - `cancelled()`, which hands back `before`.
- **Block helpers:** the pure functions move out of `project_drag.rs` without changing:
  - `drop_edge(press, dragged, target)`;
  - `block_rows`, generalised to take a predicate;
  - `swap_lands(dragged, target, pointer_index)`, the "swap only when the pointer lands on the new place" rule.
- **The hit:** `ReorderHit { dragged, target, edge }` replaces `ProjectDragHit`. It keeps the same fields and is shared by both lists.
- **Edge auto-scroll** (`reorder/edge.rs`): `edge_step(view: Rect, pointer_row: u16) -> isize` gives one row per row the pointer is past the top or bottom of the list's rows, up to `EDGE_SCROLL_MOST = 3`, and 0 inside. It runs on the selection timer, every `SELECTION_SCROLL_EVERY` (40 ms), which is already on main.
  - FEN6's #163 (`app/drag_scroll.rs`, still open) has the same rule for text selection, written inline. I'll tell FEN6 that `edge_step` is the shared version and offer to switch `drag_scroll.rs` to it once both are on main, so the rule isn't duplicated for long. Until #163 lands I can't import from it.
- **The App side** (`reorder/app.rs`):
  - `App::reorder_tick()`, called from `tick()`, auto-scrolls the list under a held drag and re-applies the move under the pointer.
  - `App::list_dragging()` replaces `project_dragging()`, and the desktop's grabbing cursor uses it.
  - Esc while a drag is held goes to `cancel_reorder()`.

The drop marks move out of `renderer/agents/drop_marks.rs` into `aura-ui-widgets/src/components/drop_mark.rs`: `DropLine`, `mark_drop`, the `─` rule, the underline and `DROP_RAIL`. The function that picks a gap row for projects (`drop_line_at`) stays in the renderer.

## The agents list on the module

`project_drag.rs` keeps only what is about projects: which rows are handles, the project and agent blocks, and the `ReorderProjects` and `ReorderAgents` events. The press becomes `ReorderPress<Pressed>`. Behaviour is the same as today, with two things added that both lists get from the module:
- **Esc cancel:** it puts the snapshot order back, and nothing is sent to the session.
- **Edge auto-scroll** through `scroll_project_rows`.

The existing PROJECTS drag tests must pass unchanged:
- `app/tests/drag_and_click.rs`, the project and agent drags;
- the tests that use `project_drag_hit`, renamed to the shared hit.

That file should drop under 300 lines.

## Channels: `app/apps/channels/drag.rs`

- **Press:** a left press on a channel row in CHANNELS is held as a `ReorderPress<String>` (the channel id). It no longer opens the channel at once. It opens on release only if the pointer never left the row, as a project header does.
  - This follows the brief: a drag must not change the open channel. Agents open on press, but a channel row has no header-like click to keep.
  - "+ New channel" is not a handle.
- **Drag:** a channel is a one-row block, and it moves under the pointer with the same swap rule.
  - The highlight stays on the dragged channel, restored by id.
  - The open channel never changes.
  - The list scrolls through `wheel_list(WheelList::Channels, ..)` at the edges, so `WheelViews` keeps the highlight rules.
- **Drawing** (`renderer/agents/channels.rs`):
  - The dragged row is lit with `selection` and gets the `▎` rail, as in PROJECTS.
  - The drop edge is underlined with the shared `mark_drop`.
  - The rows are still `list_row`.
- **Save and restore:**
  - On release, `channel_order()` (the ids in list order) is stored on the App. `LastSelection` gains `channel_order: Vec<String>`, `#[serde(default)]`, capped at 512 ids.
  - `last_selection()` writes it out and `restore_selection()` reads it.
  - `set_channels` sorts each list that arrives by its saved place. Channels it doesn't know go at the end in the order they arrived, so new channels land last.
  - Channel ids and data never change, and nothing goes to the session.
  - This is per user, because the file sits in the user's data directory next to #53's saved selection.
  - The desktop already writes this file each frame through `selection.keep`, and the CLI writes it on exit, so the order survives a restart in both.

## Desktop

- `cursor_icon` uses `list_dragging()`, so dragging a channel shows the grabbing cursor.
- Pointer rows already map through `cell_in_bands`.
- **New test** in `shell/pointer/tests/lists.rs`: press on the first channel, move the pointer by pixels down to the third row (rows 1.3 tall), release, and check the channel order. A second check confirms that a press and release on the same row only opens the channel.

## Tests

All of these fail without the change.

- **`app/reorder/tests.rs`:**
  - the threshold: moving within the press row stays a press, and the next row makes it a drag;
  - `edge_step` above, inside and below the rows, capped at the maximum;
  - `drop_edge` going down, going up, and after landing;
  - `cancelled()` returns the snapshot.
- **`app/apps/channels/tests/drag.rs`:**
  - drag a channel down two rows and drop it, then drag one up: the order is right, the open channel is unchanged, and the highlight follows the dragged channel;
  - a press and release on the same row opens the channel and doesn't reorder (the threshold);
  - Esc mid-drag restores the order and the next release does nothing;
  - holding the pointer below the rows auto-scrolls the list over ticks and keeps moving the channel;
  - `last_selection()` carries the order;
  - a new `App` with `restore_selection` and `SetChannels`, the channels in another order plus one new channel, lists them in the saved order with the new one last (survives a restart);
  - the saved order round-trips through `LastSelection::save` and `load` in a tempdir.
- **Agents:** the existing PROJECTS drag tests stay green. New tests cover Esc and edge auto-scroll in PROJECTS.
- **Desktop:** the pointer test above.

## Coordination, docs and shipping

- **Before editing**, I'll message:
  - **FEN6:** I'm sharing `edge_step`, touching `mouse.rs` in the press, drag and release routes, and the `tick` hook in `redraw.rs`. I'm not touching `drag_scroll.rs`.
  - **RUS205:** the module is generic for WORKFLOWS. I'm editing `renderer/agents/channels.rs` and `projects.rs`, and not touching the header or `agents_tab.rs`.
  - **RUS200:** I'm not touching the to-do drawer.
- **STYLEGUIDE.md:** a "Reordering lists" section on handles, the threshold, the lit row and rail, the drop line, auto-scroll and Esc, with CHANNELS and PROJECTS as its users.
- **Changelog:** `changelog.d/channel-reorder-rus206.md`.
- **Checks:** fmt, clippy (warnings in touched files), the file-size check, and tests for aura-ui-terminal, aura-ui-widgets and aura-desktop.
- **Shipping:** this machine only pushes `aura/channels-ui-polish-batch-rus206` and has no `git_ship`, so I'll merge main, push to that branch, open a PR and leave it to the merge queue. I won't merge by hand.
