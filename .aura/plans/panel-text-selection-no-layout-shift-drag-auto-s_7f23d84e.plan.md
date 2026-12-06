---
name: 'Panel text selection: no layout shift, drag auto-scroll'
overview: 'Make selecting text in the QUEUE tab and every other side, Record and docked panel purely visual. Two shared code paths cause the shift: the terminal UI acts on a press and drops the hover on drag, and the desktop painter switches a partly selected run to a different font. A selection dragged past an overflowing panel''s edge then scrolls it in every panel, with tests for both behaviours.'
created_at: 2026-12-05T20:44:03Z
author: 7183a2604d91d7080a70f7fa29aeea8a2d57d217a29274786c346f5e72f7fc2b
model: claude/claude-opus-5-5
machine: aura-rus489-7183
todos:
- id: coord
  content: Check origin for RUS472/RUS484 branches touching mouse.rs, dock_selection.rs or paint/brush; tell COO2 if they overlap
  status: pending
- id: held-click
  content: 'Terminal UI: rename DockClick to HeldClick, hold side/Record row and link clicks until release, keep the hover during a selection drag, update STYLEGUIDE'
  status: pending
- id: tui-tests
  content: 'Terminal UI tests: panel_select_steady for every right panel, drag auto-scroll for every overflowing list, fix tests that only press'
  status: pending
- id: drag-scroll-fix
  content: Fix any panel the auto-scroll test shows does not follow its selection (drag_scroll.rs or the panel's view)
  status: pending
- id: painter
  content: 'Desktop: selected.rs (run_background, grid_content, room_after, under_selection), selected-ink backgrounds in content runs, prose drawn as ink segments, caret uses run_background'
  status: pending
- id: painter-tests
  content: 'Desktop tests: partial selection keeps content and prose glyph places, highlight covers only selected glyphs, room unchanged; fix pointer tests that only press'
  status: pending
- id: ship
  content: Changelog entry, fmt, clippy -D warnings, tests of both crates, check_file_size.sh, git_ship
  status: pending
---

# Panel text selection: no layout shift, drag auto-scroll

Make selecting text in the QUEUE tab and every other side, Record and docked panel purely visual. Two shared code paths cause the shift: the terminal UI acts on a press and drops the hover on drag, and the desktop painter switches a partly selected run to a different font. A selection dragged past an overflowing panel's edge then scrolls it in every panel, with tests for both behaviours.

## Todos

- [ ] Check origin for RUS472/RUS484 branches touching mouse.rs, dock_selection.rs or paint/brush; tell COO2 if they overlap
- [ ] Terminal UI: rename DockClick to HeldClick, hold side/Record row and link clicks until release, keep the hover during a selection drag, update STYLEGUIDE
- [ ] Terminal UI tests: panel_select_steady for every right panel, drag auto-scroll for every overflowing list, fix tests that only press
- [ ] Fix any panel the auto-scroll test shows does not follow its selection (drag_scroll.rs or the panel's view)
- [ ] Desktop: selected.rs (run_background, grid_content, room_after, under_selection), selected-ink backgrounds in content runs, prose drawn as ink segments, caret uses run_background
- [ ] Desktop tests: partial selection keeps content and prose glyph places, highlight covers only selected glyphs, room unchanged; fix pointer tests that only press
- [ ] Changelog entry, fmt, clippy -D warnings, tests of both crates, check_file_size.sh, git_ship

<!-- end of generated header: edit below -->

## Why the content moves today

Three shared mechanisms make a selection change what it is drawn over. None of them is specific to QUEUE.

**1. A press on a side or Record panel row clicks it right away** (`press_panel` in `crates/ui/aura-ui-terminal/src/app/mouse.rs`). It calls `start_selection` and then `panel_press_at` in the same press. In QUEUE that click runs `click_channel_queue`, then `select_channel_queue`, then `open_merge_entry`, then `open_detail`. That chain does three things:
- It moves the list's highlight, so `WheelViews` drops the wheel position and the list scrolls to show the entry.
- It opens the merge over the chat.
- It calls `clear_selection()`, so the selection that just started is gone. With no selection, drag auto-scroll has nothing to scroll.

Records, files, trace, processes, tasks and members rows do the same: they highlight, open, or fold folders and day headings on press. `STYLEGUIDE.md` (around line 1819) already says a row that acts on a click (a merge, a to-do item, a link) acts when the button comes up on the cell it went down on, and that a drag never fires the click. The docked rows (`DockClick` in `app/dock_selection.rs`) and chat links already work that way. Side and Record panel rows do not.

**2. A selection drag clears the hover.** `drag_left` in `app/mouse.rs` sets `self.hover = None` on every drag. QUEUE draws differently under the pointer: the row's fill, the agent code's and PR's underline, and the queued time shown in full instead of `5 h ago` (`time_fact` in `renderer/channel_queue/detail.rs`). Other lists light rows and links the same way. On the first drag move the pressed row is redrawn without them.

**3. The desktop painter changes a partly selected run's font.** In `crates/surface/aura-desktop/src/paint/brush/mod.rs`, `grid_content` keeps a content-face run in the proportional face only while all its cells share one background. `select_cell` gives selected cells the accent background, so a partly selected run fails that test and is painted on the grid in the monospace face. Its glyphs jump wider and the rest of the row moves. When the whole run is selected it switches back.

The same background check also affects layout in two more places:
- `room_after` reads the run's first cell's background, so a selection changes where wide text is cut with `…`.
- `caret.rs::one_background` uses the same rule to place a caret.

Prose rows (`brush/prose.rs`) split shaping at every look change. A selection boundary inside a word therefore loses kerning, and the glyphs after it move by a pixel.

## Phase 1: Terminal UI, the press acts on release and the hover holds

All of this is in `crates/ui/aura-ui-terminal/src/app`.

- **Rename the held click.** In `dock_selection.rs`, rename `DockClick` to `HeldClick` and `SelectionState::dock_click` to `held_click`. Update `selection_state.rs` and `todo_drawer/press.rs`. Add a variant `HeldClick::Panel { pane: Pane, at: Position }`. Update the module doc so it describes the held click for docked rows and panel rows.
- **Hold row clicks in `press_panel`.** For `Pane::Side | Pane::Records`, call a new `App::press_or_hold(pane, column, row)` in `dock_selection.rs`. It holds the click when both of these are true:
  - A selection started (`select.selecting.is_some()`).
  - The target is a row or a link: `panel_target_at` gives `TargetKind::Item { part: ItemPart::Row, .. }` or `TargetKind::Link { .. }`.

  Otherwise it calls `panel_press_at` at once, as today. Tabs, the expand and scope buttons, row buttons, day headings and INFO's fold headings (`Chrome`, `Tab`, `Item { part: Button }`) keep acting on the press, as the style guide asks. The Agents panel is not selectable and does not change.
- **Run the held click on release.** `finish_selection` runs `HeldClick::Panel` with `panel_press_at(pane, at.x, at.y)` when the selection took no text. That is the case when the button comes up on the cell it went down on. A drag that selected text copies it and clicks nothing.
- **Keep the hover during a selection drag.** In `drag_left`, set `self.hover = None` only when no selection is being dragged (`select.selecting.is_none()`). Project, channel and flow drags still clear it. `release_left` already sets the hover from the pointer again.
- `mouse.rs` is at 475 of its 500 lines, so new logic goes in `dock_selection.rs`. `mouse.rs` only gets the call and the guard.
- **Update the docs.** In `STYLEGUIDE.md` near line 1819, add side and Record panel rows (a QUEUE merge, a record, a file, a trace step) to the rows that act on release. Add that while a drag selects, what was lit under the press stays lit.

## Phase 2: Terminal UI, drag auto-scroll in every panel

The scroll machinery already exists in `app/drag_scroll.rs`: scroll views for the chat body, every Records tab and every side tab including QUEUE (`channel_queue_view`). The redraw tick drives it, and the desktop paces ticks on `selection_scrolling()`. It never ran in QUEUE because the press cleared the selection, and only TASKS has a test.

- Add a table-driven test over every right-panel list (reuse `wheel_every_list::{app, fill_side, fill_records}`; move `right_panels()` there so both test files share it). For each list whose rows overflow, the test:
  - presses on a row;
  - drags below the rows and calls `scroll_under`;
  - asserts the view's top from `scroll_view_at` grew, the highlight did not move, and the last row is drawn selected;
  - drags above the rows and asserts it scrolls back;
  - releases and asserts scrolling stops.
- Fix any panel the test shows does not follow. The likely cause is a rows `Rect` that changes between frames, which breaks the `*area == bounds` match in `selection_view_top`. Fix it in `drag_scroll.rs` or in that panel's view accessor.

## Phase 3: Desktop painter, the selection is drawn over the layout

All of this is in `crates/surface/aura-desktop/src/paint/brush`.

- **New module `selected.rs`.** It holds the selection-aware layout rules, and `grid_content` and `room_after` move into it from `mod.rs`, which is at 450 lines:
  - `is_selected(cell)`: the cell has `Modifier::REVERSED`, the mark `select_cell` documents.
  - `run_background(row, run) -> Option<Color>`: the one background the run's unselected cells share; the selection's own when every cell is selected; `None` when unselected cells differ.
  - `grid_content` keeps a run proportional when `run_background` is `Some`.
  - `room_after` compares blanks against `run_background` and lets selected blanks through, so the cut with `…` stays where it was.
  - `under_selection(looks, row, runs)`: a copy of the looks in which each selected cell of a proportional run takes the run's background. `piece` uses it for `backgrounds`, so the grid paints no accent at cell positions under proportional glyphs.
- **Shared ink segment in `content.rs`.** Make `Segment` carry its font size and whether it advances by symbol width (content runs) or one cell per cell (prose, which packs several characters into a cell). Give each `Ink` a `selected` flag. Add `ink_backgrounds`: each selected ink is filled from its text's start to the next ink's start, both measured with `prefix_width`. The last selected ink of a run that reaches the run's end extends to `x_at(run.end)`, so it meets the highlight continuing in the grid cells after it. These fills are pushed after the grid backgrounds, so they sit on top.
- **Prose (`prose.rs`).** Non-code stretches are drawn as these segments at the prose size: one shaping per face, with each ink's background, glyph colour and decoration taken from its own cells. Inline code keeps `prose_run` in the monospace face.
- **Caret (`caret.rs`).** Replace `one_background` with `run_background(..).is_some()`. This is a two-line change.
- Correct the `piece` doc comment that says a partly selected run stays monospace.

## Tests

- **Terminal, no shift (new `app/tests/panel_select_steady.rs`).** For every right-panel list:
  - Move the pointer onto a row and draw. Press, drag two rows within the list and draw.
  - Assert the panel area's symbols are identical, the hover and highlight are unchanged, no detail view opened, and the selection is not empty.
  - Release, and assert no click fired and the text was copied.

  A second test checks that a QUEUE entry pressed and released on the same cell still opens its merge, and that a day heading still folds on the press.
- **Terminal, auto-scroll.** The Phase 2 test.
- **Desktop (`paint/tests/selection.rs`, `paint/tests/prose.rs`).**
  - A content run partly selected keeps every glyph's place and atlas pixels, the same comparison the shimmer test in `paint/tests/content.rs` makes.
  - Its highlight quad covers the selected glyphs and none of the others.
  - A wide run (`AURA` style) with the selection over the blanks after it keeps the same room and no `…`.
  - A prose row selected from the middle of a word keeps every glyph's place.
- **Existing tests that only press.** Update the ones that send just `Down` on side or Record panel rows and expect the click, such as `detail_tests::click_record` and `click_sandbox`, `memory/tests::click`, and desktop pointer tests: they now send `Down` and `Up`.

## What could go wrong

- **Other agents' files.** RUS472 (mouse selection in text inputs) may touch `app/mouse.rs` or `paint/brush/caret.rs`, and RUS484 (zui extraction) may move the desktop's paint code. Before editing, check `git ls-remote --heads origin` for their branches and diff them against these files. If they overlap, tell COO2 instead of duplicating the work. Text inputs (`input_select.rs`, `selected_style` and the input renderers) are not touched.
- **Fold chevrons.** Rows that fold on click now flip on release. The desktop already watches a pressed row for 500 ms for an arrow that flips (`shell/pointer/turn.rs`), so the turn animation still plays for a normal click.

## Decisions

- **Rows act on release; tabs, buttons and fold headings act on press.** This follows the existing style guide instead of a new rule.
- **Auto-scroll starts when the pointer is past the rows' top or bottom,** not on the first or last row, as `drag_scroll.rs` documents. The header and border rows around every panel's rows can always be reached.
- **The docked rows under the chat are left out of drag auto-scroll.** In the queued messages panel, a vertical drag off an entry moves the entry. The to-do drawer drops its selection on scroll by design and scrolls by entries of uneven height. Both still get the no-shift painter fix. Drag auto-scroll in the to-do drawer is a follow-up.

## Finishing

- Work on the current branch `aura/panel-text-selection-no-layout-shift-dra-rus489`.
- Add `repos/aura-harness/changelog.d/panel-text-selection-no-layout-shift-dra-rus489.md` with a "Fixed" entry.
- From `repos/aura-harness`, run:
  - `cargo fmt --all`
  - `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
  - `cargo test -p aura-ui-terminal`
  - `cargo test -p aura-desktop`
  - `bash scripts/check_file_size.sh`
- Then `git_ship`.
