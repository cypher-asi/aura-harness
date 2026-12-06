---
name: Mouse selection in every line-editor field
overview: Give the list search boxes, the group rename heading and the channel form's text fields the chat input's mouse behaviour (drag, Shift+click, double and triple click, no jump, drag-past-edge scroll, the shared text menu) in the terminal and the desktop, through one shared field layer rather than per-field code.
created_at: 2026-12-05T21:07:13Z
author: f8b56d67e85f870766779228caffe31073ba486356804476b3425bd3dd7e510a
model: claude/claude-opus-5-5
machine: aura-rus472-f8b5
todos:
- id: branch
  content: 'Start a branch from the #655 branch (git_start_task with that target)'
  status: pending
- id: line-view
  content: Add components/line_view.rs (window with pinned start, byte_at, selection spans) and move SearchField, heading edit_row and channel form value line onto it
  status: pending
- id: line-field
  content: 'Add app/line_field: FieldId, line_field_mut, LineDrag shared with InputDrag, FieldCells recorded by the three renderers'
  status: pending
- id: pointer
  content: 'Pointer routing: text_field_mouse (press, drag, release, right press), edge autoscroll on tick, channel form via modal_mouse'
  status: pending
- id: menu
  content: 'TextTarget::Field menu: items, enabled states, Cut/Copy/Paste/Select all on fields, menu over the channel form, rename paste'
  status: pending
- id: desktop
  content: 'Desktop: text_column_at via caret_x and Shell::cell_at refinement on field text'
  status: pending
- id: tests
  content: 'Tests: line_view units, field_pointer App tests, text menu field tests, desktop field_select'
  status: pending
- id: ship
  content: 'Docs and changelog, fmt, clippy -D warnings, check_file_size.sh, crate tests; ship after #655 lands'
  status: pending
---

# Mouse selection in every line-editor field

Give the list search boxes, the group rename heading and the channel form's text fields the chat input's mouse behaviour (drag, Shift+click, double and triple click, no jump, drag-past-edge scroll, the shared text menu) in the terminal and the desktop, through one shared field layer rather than per-field code.

## Todos

- [ ] Start a branch from the #655 branch (git_start_task with that target)
- [ ] Add components/line_view.rs (window with pinned start, byte_at, selection spans) and move SearchField, heading edit_row and channel form value line onto it
- [ ] Add app/line_field: FieldId, line_field_mut, LineDrag shared with InputDrag, FieldCells recorded by the three renderers
- [ ] Pointer routing: text_field_mouse (press, drag, release, right press), edge autoscroll on tick, channel form via modal_mouse
- [ ] TextTarget::Field menu: items, enabled states, Cut/Copy/Paste/Select all on fields, menu over the channel form, rename paste
- [ ] Desktop: text_column_at via caret_x and Shell::cell_at refinement on field text
- [ ] Tests: line_view units, field_pointer App tests, text menu field tests, desktop field_select
- [ ] Docs and changelog, fmt, clippy -D warnings, check_file_size.sh, crate tests; ship after #655 lands

<!-- end of generated header: edit below -->

## Where things stand

PR #655 (`aura/text-input-selection-and-context-menu-rus472`) hasn't landed yet. It gives the chat input mouse selection (`app/input_pointer/`). The rules behind it are pure and already shared: `SelectUnit`, `unit_at` and `extend` in `app/line_select/units.rs`, plus `ClickCounter`. Its other pieces are shared too: Shift+keys in `line_edit` and the context menu component (`components/menu/`).

The other fields on the shared editor are the list search row (`app/list_search/`), the group rename heading (`app/apps/channels/rename.rs`) and the channel form's Slug, Title and Description fields (`app/channel_form/`). For these the mouse only focuses the field (search) or does nothing (rename heading, channel form). Each one also draws and scrolls its text differently:

- The search row and the heading both use `split_at_caret` (`components/list_heading.rs`). It drops text from the left so the caret stays in view, so moving the caret moves the text.
- The channel form uses `caret_line` (`components/modal/parts.rs`), which inserts a caret glyph between characters. That glyph takes a column, so every caret move shifts the text after it.

None of them records where its text was drawn, so a press can't be mapped to a character.

## Design

The behaviour lives in one shared field layer: a widget for the look and an App module for the pointer. Each field only names itself and reports where it drew. RUS484 can lift both pieces into zui as they are.

**Shared single-line view (`aura-ui-widgets`, new `components/line_view.rs`).**
- `LineView::lay(text, caret, selection, room, pinned_start)` decides which bytes are shown. It keeps `pinned_start` while the caret stays inside the window and otherwise scrolls only as far as needed to bring the caret back into view. It returns the first byte shown, the caret's column, and the spans with the selection in the theme's selection colours.
- `LineView::byte_at(column)` maps a column back to a byte using display widths. A cell on the right half of a wide character counts as after it, and a column past the end counts as the end. A column left of the text gives `Before` and one past `room` gives `After`.
- `SearchField`, the heading's `edit_row` and the channel form's value line all draw through `LineView`, replacing `split_at_caret` and `caret_line`. The caret no longer takes a column:
  - The search row keeps its terminal cursor.
  - The heading keeps its lit caret cell.
  - The channel form's focused field shows the caret as a lit cell, as the heading does, instead of the inserted `▏` glyph. This is the one visible change, and it's what stops the text jumping. It's recorded as a decision.

**Shared pointer layer (`aura-ui-terminal`, new `app/line_field/`).**
- `FieldId` names a field: `Search(SearchList)`, `GroupRename`, or `ChannelForm(ChannelField)`.
- `App::line_field_mut(id)` gives the editor's parts: text, cursor, selection, and a new `pinned: Option<usize>` (the first shown byte). The chat input stays on its own path, because it also has rows, chips and a box scroll.
- `LineDrag` holds the anchor range, the unit, the text length and the edge it's held past. It moves out of `InputDrag`, which now wraps it, so the chat input and the fields run the same press/extend code. The invariant stays: a drag ends when its text's length changes or on any key.
- Renderers record each drawn field in a new `areas.text_fields: Vec<FieldCells>`: id, first text column, row, room, and the first byte shown.
  - The search row records from `agents/` where the search row is drawn.
  - The heading records from `agents/channels.rs`.
  - The channel form records from `modals/channel_form.rs`, at `ModalArea::body.y` plus the value line's index.
- `App::text_field_mouse(mouse)` runs early in `mouse_taken_first`, and from `modal_mouse` for the channel form. It ahead of `list_search_mouse` and `group_rename_mouse`, which keep their focus and finish behaviour for presses that aren't on the text.
  - **Left press on a field's text:** focus the field (search, or the form's field), count clicks with the App's `ClickCounter` (cells, slop 0), read Shift from the event, pin the shown start, and press.
  - **Drag:** extend by the press's unit. Held past either end of the field, the App's tick steps one character a tick in that direction, and the pinned window follows, so the field auto-scrolls. `selection_scrolling()` reports it, so the desktop keeps ticking.
  - **Release:** ends the drag.
  - **Right press:** focus the field and open the text menu on it, keeping the selection.
  - Triple click selects the whole field, since each field is one line.

**One text menu.**
- `TextTarget` gains `Field(FieldId)`. The items and enabled states use the same rules as the input:
  - Cut and Copy need a selection.
  - Paste is off only when the clipboard is known to be empty (`peek_clipboard`).
  - Select all needs text that isn't all selected already.
- Running an item:
  - Cut, Copy and Select all go through `line_field_mut` (copy uses `copy_chat_text`).
  - Paste focuses the field and asks for the clipboard. `handle_paste` already routes text to a focused search or the channel form; it gains the group rename, on one line, through the shared editor's replace-selection path.
- The channel form is a modal, so its text menu needs a way through. `context_menu_allowed` admits a `Field(ChannelForm(_))` menu while the form is open. `handle_key` and `modal_mouse` give an open menu the key or event before the form, as `prompt_mouse` does for the input. The menu is already drawn in the popup layer over the modal layer.

**Desktop.** The desktop needs no selection logic of its own: presses, drags and releases already reach the App through `send_mouse`, and its click counter is the App's. The one thing it adds is precise columns. The search row and the heading are set in the proportional face, narrower than their cells, so the grid cell under the pointer isn't the character under it.
- A new `Painter::text_column_at(view, cell, x)` (`paint/cursor.rs` or a new `paint/text_column.rs`) picks the column whose `Brush::caret_x` is nearest to the pointer's x on that row. This is the same measurement the search caret is painted with.
- `Shell::cell_at` uses it when `App::text_field_at(column, row)` says the cell is a field's text.
- The channel form sits in grid cells inside a modal, so its columns are exact already.

## What could go wrong

- **Hover:** refining the column could move hover targets. It only applies inside a field's recorded text columns, which hold no buttons (the search row's `+` sits outside its room).
- **Rename heading:** the heading's press handling finishes the rename on a press elsewhere. Right-clicks on the heading must now be kept, and a right-click elsewhere must still finish the rename and open the row menu as today.
- **Ship order:** this branch starts from the #655 branch. `git_ship` waits for #655 to be on `main` (check `git log origin/main`), then merges `main` before queueing.

## Decisions

- The channel form's focused field shows its caret as a lit cell instead of an inserted `▏` glyph, so text never shifts under the pointer.
- The chat input keeps its own row-aware path. The fields share `LineDrag`, `LineView` and the text menu with it.
- A drag past a single-line field's end scrolls it one character per tick.

## Tests

- **`line_view` unit tests (table-driven):** the window keeps its pinned start and scrolls minimally; columns map to bytes with wide characters; `Before` and `After` past the ends.
- **`app/tests/field_pointer.rs`:** for each field kind on a drawn `TestBackend` screen:
  - click places the caret, and the text doesn't move (cells compared before and after);
  - drag selects;
  - Shift+click extends;
  - double-click takes a word and triple-click the whole field;
  - typing replaces the selection and Backspace removes it;
  - a drag held past the right end scrolls on ticks.
- **`context_menu/tests/text_menu.rs`:** a right-click on the search, the heading and a form field opens Cut, Copy, Paste and Select all with the right disabled set. Cut, Copy and Select all act on that field, and Paste is routed to it.
- **Desktop `shell/pointer/tests/field_select.rs`:** on the search row a drag between two painted characters selects exactly them (the column refinement); a double click selects a word.
- **Checks:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` (or the three crates), `bash scripts/check_file_size.sh`, and `cargo test -p aura-ui-widgets -p aura-ui-terminal -p aura-desktop`. Then update `docs/cli.md`, add the changelog entry and run `git_ship`.
