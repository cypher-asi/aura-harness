---
name: Right-click menu as a pure overlay
overview: The right-click menu is drawn into the cell grid before the frame's bookkeeping runs, so the desktop lays out the proportional text, list bands and chat around the menu, and text beside or under it moves. Draw the menu after that bookkeeping, keep what it hid, and have the desktop paint the frame as if no menu were open with the menu on top as its own layer.
created_at: 2026-12-05T04:05:53Z
author: 9e52fc880acb5dbdb605c04b962775ed9bca076ec821e72c4aec0de116e983d6
model: claude/claude-opus-5-5
machine: aura-rus444-9e52
todos:
- id: start
  content: git_start_task; tell RUS442 which files this touches (menu draw order, MenuOverlay, desktop paint/menu + pointer)
  status: pending
- id: tui-overlay
  content: Add MenuOverlay (areas, hidden cells, covers, restore) and App::menu_overlay, reset each frame, re-export
  status: pending
- id: tui-order
  content: Draw the right-click menu after drop_covered in renderer::render, snapshotting cells under menu and submenu
  status: pending
- id: tui-tests
  content: 'TUI tests: cells outside menu unchanged, restore equals no-menu frame, runs/prose/bands equal, same after close'
  status: pending
- id: desk-base
  content: 'Desktop: keep base cells (overlay restored) for View, chat GridCells, chrome model and overview shots'
  status: pending
- id: desk-paint
  content: 'Desktop: paint/menu.rs paints the menu as its own top layer with an opaque fill'
  status: pending
- id: desk-pointer
  content: 'Desktop: on_menu helper; cell_at, over_chat, input presses, canvas_point and chrome skip under the menu'
  status: pending
- id: desk-tests
  content: 'Desktop pixel tests: input paste menu, chat, project, channel, queue/todo row; menu items still clickable'
  status: pending
- id: ship
  content: Changelog fragment; fmt, clippy -D warnings, file-size check, tests of both crates; git_ship
  status: pending
---

# Right-click menu as a pure overlay

The right-click menu is drawn into the cell grid before the frame's bookkeeping runs, so the desktop lays out the proportional text, list bands and chat around the menu, and text beside or under it moves. Draw the menu after that bookkeeping, keep what it hid, and have the desktop paint the frame as if no menu were open with the menu on top as its own layer.

## Todos

- [ ] git_start_task; tell RUS442 which files this touches (menu draw order, MenuOverlay, desktop paint/menu + pointer)
- [ ] Add MenuOverlay (areas, hidden cells, covers, restore) and App::menu_overlay, reset each frame, re-export
- [ ] Draw the right-click menu after drop_covered in renderer::render, snapshotting cells under menu and submenu
- [ ] TUI tests: cells outside menu unchanged, restore equals no-menu frame, runs/prose/bands equal, same after close
- [ ] Desktop: keep base cells (overlay restored) for View, chat GridCells, chrome model and overview shots
- [ ] Desktop: paint/menu.rs paints the menu as its own top layer with an opaque fill
- [ ] Desktop: on_menu helper; cell_at, over_chat, input presses, canvas_point and chrome skip under the menu
- [ ] Desktop pixel tests: input paste menu, chat, project, channel, queue/todo row; menu items still clickable
- [ ] Changelog fragment; fmt, clippy -D warnings, file-size check, tests of both crates; git_ship

<!-- end of generated header: edit below -->

## What causes the shift

Every right-click menu, including the input's text menu (Cut, Copy, Paste, Select all), the chat's Copy menu, project, agent, channel and queue rows, and dropdowns, goes through one `ContextMenu`. `renderer::render_popups` draws it with `render_context_menu` (in `crates/ui/aura-ui-terminal/src/renderer/mod.rs`), and only after that does `drop_covered` record the frame for the front end. The trouble is that this record treats the menu's cells as part of the layout:

- `collect_content_runs` (`app/prose.rs`) builds runs of proportional text from cells marked as content. The menu's cells have no mark, so a run the menu crosses becomes two runs. The desktop (`paint/brush/content.rs`) sets each run left-aligned from its first column. The words right of the menu used to follow the proportional text, which is narrower than the cells. Now they start back at their grid column, so they jump right.
- `drop_covered_prose` drops any chat or plan prose row the menu touches. The desktop then paints that whole row on the monospace grid, and its packed text moves.
- `cover_list_bands` records the menu as covered. In `paint/bands.rs`, `uncovered` and `cut_bands` then cut the row's content runs at the menu's edges, which causes the same jump in side lists and the drawers under the chat.
- The native chat's and input's clip rects, the canvas clips and the chat's border rims (`chat/rims.rs`) are also read from the grid with the menu in it. A menu over the body's first column on a border row changes where the chat's blocks end, which moves the conversation.

In a plain terminal, ratatui draws the menu over the cells, so nothing moves there. The shift is in how the desktop reads the grid after the menu is drawn into it. The terminal still gets tests to keep it that way.

## The fix: base frame plus menu layer

The fix makes the menu a separate layer instead of patching each consumer.

In the terminal UI:
- Move `render_context_menu` out of `render_popups` and call it last in `render`, after `drop_covered`. All of the frame's bookkeeping (content runs, prose rows, band copies and covers, clips, links, copy buttons, the smooth-scroll print) then describes the frame without the menu. The terminal's output stays the same: the menu is still drawn over the same cells. A modal releases the menu (`release_pointer`), so the two never draw together. In a prompt-answer state, the input's text menu now draws over the prompt, which is the right stacking for the newest popup.
- Add `MenuOverlay` in a new `app/context_menu/overlay.rs`. It holds the areas of the menu box and its submenu box, and copies of the cells each box hid, taken just before that box is drawn. It offers `areas()`, `covers(x, y)` and `restore(&mut [Cell], cols)`. `restore` puts the hidden cells back, the submenu's first, because the submenu may overlap the menu. `App::menu_overlay()` exposes it. It is cleared when `render` starts and set by `render_context_menu`, and the type is re-exported from `lib.rs`.
- Mouse handling needs no change. While the menu is open, `context_menu_mouse` already takes every press and every move over the menu before the hit tables below it are read.

In the desktop (`crates/surface/aura-desktop`):
- `Shell::render_front` (`shell/refresh.rs`) keeps `cells` as drawn, with the menu, for `text()`, selection and pointer code. It also keeps base cells: a copy with `MenuOverlay::restore` applied, and only while a menu is open. The painter's `View.cells`, the chat's `GridCells` and the chrome model are built from the base. The overview's thumbnails (`shell/overview/shot.rs`) restore the base as well, so a thumbnail never shows a passing menu.
- A new `paint/menu.rs` gives `Painter` a `menu: Layers` set from the overlay's areas and the drawn cells (for example `Painter::set_menu`). It paints each area row by row: first an opaque fill of the area's pixels, then the row's cells through `brush.piece` with no content runs or prose. These layers go into the scene after `top` and the riding chat, and before the lightbox veil. Everything under the menu is then painted exactly as it would be with no menu, and the menu covers it. `paint/mod.rs` is at 487 lines, so it gets only the field, the call and the scene lines.
- The pointer gets a `Shell::on_menu(in_grid) -> Option<Position>` helper in a new `shell/pointer/menu.rs`. It returns the plain grid cell under the pointer when the overlay covers that cell. It is used where the window would otherwise send the pointer to something drawn under the menu:
  - `cell_at` in `glide.rs` returns the plain cell, not one mapped through stretched band rows.
  - `over_chat`, `press_input_text` and `press_input_token` in `pointer/chat.rs` skip the menu.
  - `canvas_point` in `pointer/canvas.rs` skips the menu.
  - The chrome's pointer in `point_grid` is cleared over the menu. `pointer/mod.rs` is at 491 lines, so this is a one-line change.

## How it is tested

- **Terminal UI, new `app/context_menu/tests/overlay.rs`.** Each case puts the pointer on a spot so that its row is lit the same way as the row the menu lights, then draws. It right-clicks the same spot and draws again. It checks three things:
  - Every cell outside `menu_overlay().areas()` is the same as before.
  - Restoring the overlay gives exactly the first buffer.
  - `content_runs()`, `prose_rows()` and `list_bands()` are the same.

  It then presses Esc, moves the pointer back and draws a third time, which must equal the first draw. The cases are the input's paste menu, the chat's text menu, a project row and a channel row. One case uses a tall list pitch, so the menu crosses a list band.
- **Desktop, new `shell/pointer/tests/menu_overlay.rs`.** It does the same with `Stage::pixels()`. Every pixel outside the menu's pixel boxes is the same with and without the menu, and the frame after closing it equals the frame before. The cases are the input's paste menu over text and drawers, a right click in the native chat, a project row, a channel row and a to-do or queue row (reusing `channel_with_todos`). It also clicks a menu item drawn over the native chat and over a band, to show the pointer still reaches the menu.
- The existing menu tests (`menus.rs`, `queue_menu.rs`, `native_notice.rs`, `context_menu/tests/*`) must still pass.

## Working beside RUS442

RUS442's hover bug (a lit todo-queue row shifting its text) is in how a lit row is painted, probably the uniform-background rule in `grid_content`. It is not in how the menu is layered. This change leaves `paint/brush`, `grid_content` and the lit-row styles alone. The tests hover the row in both frames, so their result does not depend on that fix. I will tell RUS442 which files I am changing so we don't both edit the same ones.

## Checks and shipping

All commands run from `repos/aura-harness`:
- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

The changelog fragment goes in `repos/aura-harness/changelog.d/<branch>.md` under Fixed. The branch ships with `git_ship`.
