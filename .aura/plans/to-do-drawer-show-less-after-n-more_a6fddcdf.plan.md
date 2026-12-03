---
name: 'To-do drawer: Show less after +N more'
overview: Add a "Show less" row at the end of the loaded open to-dos in the chat's to-do drawer that returns it to its first view, with "+N more" back. It works by click and by Alt+L, in the terminal UI and in the desktop, which draws the same grid.
created_at: 2026-12-02T22:04:12Z
author: 42ef98494d3132db0be0497aab07b6fed2f14ae0155367c88680c25db5d04667
model: claude/claude-opus-5-5
machine: aura-rus247-42ef
todos:
- id: start
  content: git_start_task for the Show less work
  status: pending
- id: rows
  content: Add Entry::ShowLess, its line and Drawn.less in renderer/todo_drawer
  status: pending
- id: app
  content: Add show_less_todos, click/hover handling and less_hovered in app/todo_drawer
  status: pending
- id: keys
  content: Bind Alt+L to show_less_todos in app/keys/normal.rs
  status: pending
- id: tests-term
  content: Add renderer/todo_drawer/tests/show_less.rs (expand, collapse, expand; keys; long list; maximized; hover)
  status: pending
- id: tests-desktop
  content: Add aura-desktop pointer test todo_show_less.rs, grid and host chat
  status: pending
- id: docs
  content: Update module docs, STYLEGUIDE.md and add the changelog.d entry
  status: pending
- id: verify
  content: Run fmt, clippy -D warnings, crate tests and check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# To-do drawer: Show less after +N more

Add a "Show less" row at the end of the loaded open to-dos in the chat's to-do drawer that returns it to its first view, with "+N more" back. It works by click and by Alt+L, in the terminal UI and in the desktop, which draws the same grid.

## Todos

- [ ] git_start_task for the Show less work
- [ ] Add Entry::ShowLess, its line and Drawn.less in renderer/todo_drawer
- [ ] Add show_less_todos, click/hover handling and less_hovered in app/todo_drawer
- [ ] Bind Alt+L to show_less_todos in app/keys/normal.rs
- [ ] Add renderer/todo_drawer/tests/show_less.rs (expand, collapse, expand; keys; long list; maximized; hover)
- [ ] Add aura-desktop pointer test todo_show_less.rs, grid and host chat
- [ ] Update module docs, STYLEGUIDE.md and add the changelog.d entry
- [ ] Run fmt, clippy -D warnings, crate tests and check_file_size.sh
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## How it works today

The chat's task list is the to-do drawer, between the chat body and the input (`crates/ui/aura-ui-terminal/src/renderer/todo_drawer/`, state in `src/app/todo_drawer/`). In its first view it shows up to `MAX_TODO_ROWS` rows around the item in progress, and the header shows a muted `+N more` (`list_drawer::more_label`). A click on it, or `Alt+M`, calls `App::load_more_todos` in `app/todo_drawer/paging.rs`. That sets `Paging` and lists the loaded items in order, in a window of at most `MAX_LOADED_ROWS` that scrolls. Only folding the drawer, switching agents or the list shrinking calls `reset_todo_paging`, which brings the first view back. Nothing in the drawer offers that directly.

The desktop (`crates/surface/aura-desktop`) draws the same terminal UI on its grid, and clicks and keys reach the same `App`. The native wgpu chat (`AURA_DESKTOP_NATIVE_CHAT`, `App::set_host_chat`) paints only the conversation body. The drawer stays on the grid. So one change in `aura-ui-terminal` covers the terminal, the desktop and the native chat. Nothing is added under `desktop/chat`, so this work stays clear of RUS244's wgpu files and RUS234's icon swaps.

## The Show less row

A new `Entry::ShowLess` in `renderer/todo_drawer/rows.rs` takes one row. `entries()` pushes it right after the loaded open items, before the "Finished to-dos" row, whenever `app.todo_loaded()` is `Some`. Being the last open-item row, it is the end of the list that expanded. It is left out while the drawer is maximized, because maximized the drawer loads pages on its own (`load_while_maximized`), so showing less would undo itself at once.

It is drawn by a small `show_less_line` with `list_row_with_detail`, a blank icon and the text `Show less`. That puts it in the column where item text starts. It is muted, and `foreground` under the pointer, as `+N more` is. It has no glyph, so it needs no icon swap. While the loaded items scroll, it scrolls with them and comes into view at the end.

In `renderer/todo_drawer/mod.rs`:

- The render-side `Drawn::note` records the row's `Rect` in a new `less` field.
- `draw_rows` passes it to `app.note_todo_window(..., drawn.less)` in place of today's unused `None`.
- The hover `lit` match gives the new variant `false`.

## App state, mouse and keys

All of this goes in `app/todo_drawer/paging.rs`, so `app/todo_drawer/mod.rs` (460 lines) grows only by a few lines.

- `Drawn` gains `less: Option<Rect>`. `note_todo_window` stores it, replacing its unused `_more` parameter. A frame without the row clears `less_hovered`.
- `show_less_todos(&mut self) -> bool` calls `reset_todo_paging()` and clears the hover when pages are loaded and the drawer is not maximized. It returns whether it did anything. `reset_todo_paging` already puts back the first view the `+N more` click left, so the same rows and the same `+N more` return. A later click on `+N more` loads from there as before.
- `click_todo_less(column, row) -> bool` takes a left press on the recorded row: it clears the selection and calls `show_less_todos`.
- `hover_todo_less(column, row)` sets `less_hovered`, and `todo_less_hovered()` reads it for the renderer.

The changes to `app/todo_drawer/mod.rs`:

- Add a `less_hovered: bool` field to `TodoDrawer`.
- In `todo_drawer_mouse`, change the first left-press check to `self.click_todo_maximize(column, row) || self.click_todo_less(column, row)`, so the function does not grow past 50 lines.
- Call `hover_todo_less` from `hover_todo_drawer`, and clear the flag in `drop_todo_drawer_hover`.
- Add `less_hovered` to `todo_drawer_pointer_state`, which becomes a 3-tuple, so moving onto the row redraws it lit.

Keyboard: `Alt+L` calls `show_less_todos` in `app/keys/normal.rs`'s `alt_shortcut_key`, next to `Alt+M`. Alt+L is free there and the desktop passes it through (`shell/keys.rs` only takes digits with Alt). I'm making Alt+L its own key rather than turning Alt+M into a toggle: Alt+M still has pages to load in a long list.

## Tests

Terminal tests go in a new `renderer/todo_drawer/tests/show_less.rs`, added with `mod show_less;` in `tests.rs`. They reuse `open_list`, `tall`, `alt` and `scroll_to_end` from `tests/paging.rs`, which become `pub(super)`.

- **Click, collapse, click again.** Eight open items show `+3 more` and no `Show less`. A click on `+3 more` lists `Item 7`, with `Show less` on a row below it and no ` more`. A click on `Show less` gives exactly the first screen's rows, with `todo_loaded() == None`. A second click on `+3 more` gives the loaded screen again.
- **Alt+M, Alt+L, Alt+M.** Alt+M, then Alt+L, then Alt+M gives the same three screens. A second Alt+L does nothing.
- **A long, scrolling list.** With 60 items, after `+55 more`, `scroll_to_end` shows `Show less` under `Item 24`. Clicking it brings back `+55 more` and the first rows.
- **Maximized.** A maximized drawer shows no `Show less` and `show_less_todos()` is false.
- **Hover.** A pointer move onto the row sets `todo_less_hovered()`, and a frame without the row clears it.

The desktop test is a new `crates/surface/aura-desktop/src/shell/pointer/tests/todo_show_less.rs`, added in `pointer/tests/mod.rs`. It is table-driven over the grid chat and `set_host_chat(true)`. It seeds six or more open to-dos and finds `+N more` in `stage.shell.text()`, parsing N rather than fixing it. Then it clicks it through `cell_point`, clicks `Show less`, checks `+N more` is back and `Show less` gone, and clicks `+N more` again. It also checks `stage.key(ModifiersState::ALT, Press::typing("l"))` collapses.

## Docs and checks

Doc updates:

- Update the module docs in `renderer/todo_drawer/mod.rs` and `app/todo_drawer/mod.rs`.
- Update the `TODO_PAGE` doc in `paging.rs`.
- Update the to-do drawer paragraph in `crates/ui/aura-ui-terminal/STYLEGUIDE.md`: the muted `Show less` row, its click and `Alt+L`.
- Add `changelog.d/chat-task-list-show-less-after-n-more-rus247.md` under `repos/aura-harness`.

Run from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal todo_drawer`, then the full `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

Every file stays under 500 lines. `rows.rs` grows from 391 to about 410, and `app/todo_drawer/mod.rs` to about 466. Then ship with `git_ship`.
