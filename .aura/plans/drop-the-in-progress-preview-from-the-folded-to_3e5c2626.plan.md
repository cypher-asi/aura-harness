---
name: Drop the in-progress preview from the folded to-do drawer
overview: The stray muted line under the chat is the to-do drawer's folded header, which adds the in-progress item's text after its counts. Remove that text so a folded drawer reads just like an open one's header, and add tests for channel and member chats in the terminal and on the desktop.
created_at: 2026-12-05T01:16:44Z
author: 4f620e854232c675aeea01dcf241f18d806a359ddf4cef562b623f1d0431b748
model: claude/claude-opus-5-5
machine: aura-rus426-4f62
todos:
- id: remove-preview
  content: Remove the folded header's in-progress text from heading() in renderer/todo_drawer/mod.rs, plus MIN_FOLDED_TEXT and unused imports
  status: pending
- id: docs
  content: Update the todo_drawer module/heading docs and docs/cli.md line 237
  status: pending
- id: fix-existing-test
  content: Flip the folded-header assertion in a_click_on_the_header_folds_the_drawer_to_one_row
  status: pending
- id: new-tests
  content: 'Add renderer/tests/todo_drawer_folded.rs: channel and member chat, terminal and desktop pitch, folded has no preview and no gap, open unchanged'
  status: pending
- id: changelog
  content: Add changelog.d/hide-collapsed-preview-row-above-input-rus426.md
  status: pending
- id: gates-ship
  content: Run fmt, clippy -D warnings, aura-ui-terminal tests and file-size check, then git_ship
  status: pending
---

# Drop the in-progress preview from the folded to-do drawer

The stray muted line under the chat is the to-do drawer's folded header, which adds the in-progress item's text after its counts. Remove that text so a folded drawer reads just like an open one's header, and add tests for channel and member chats in the terminal and on the desktop.

## Todos

- [ ] Remove the folded header's in-progress text from heading() in renderer/todo_drawer/mod.rs, plus MIN_FOLDED_TEXT and unused imports
- [ ] Update the todo_drawer module/heading docs and docs/cli.md line 237
- [ ] Flip the folded-header assertion in a_click_on_the_header_folds_the_drawer_to_one_row
- [ ] Add renderer/tests/todo_drawer_folded.rs: channel and member chat, terminal and desktop pitch, folded has no preview and no gap, open unchanged
- [ ] Add changelog.d/hide-collapsed-preview-row-above-input-rus426.md
- [ ] Run fmt, clippy -D warnings, aura-ui-terminal tests and file-size check, then git_ship

<!-- end of generated header: edit below -->

## What draws the row

The row is the **to-do drawer's header while the drawer is folded**. The drawer sits between the Chat body and the input (`crates/ui/aura-ui-terminal/src/renderer/todo_drawer/mod.rs`). Folded, it is one row framed by the Chat body's bottom border above and its own bottom border below. Those are the two thin grey rules in the screenshot. Here "closed" means folded: a click on the header, the `—` toggle or `/todos` does it.

The `heading` function (around lines 430-475) does this on purpose. When `app.todo_drawer_folded()` is set, it finds the first `TodoState::InProgress` item and appends two spaces, then that item's text, truncated and muted. That is the grey "Chat views (channel + member panel)..." text. The open header never does this, so the text only shows when the drawer is folded, as the user said. The module doc (lines 23-24) and `docs/cli.md` line 237 describe the behavior ("Folded, the item in progress follows the count"; "which then shows the item in progress").

There is no separate desktop front end in this repo. The desktop draws this same renderer's buffer, with hosted icons and a taller list pitch. So one fix covers the terminal and the desktop, and the channel chat and a member's chat, since all of them use `todo_drawer::render`.

## The change

The decision is to remove only the preview text and keep the header row. The open drawer has that same header row (chevron, TO-DO, counts, maximize and fold toggle), and it is the only control that reopens a folded drawer with the mouse. Removing the whole row would leave no way to open the drawer again except `/todos`. Removing the text also leaves no gap: the folded drawer stays the header plus its bottom border (`height` already returns `BORDER_ROWS + 1`), and the only change is that the muted span is gone.

- In `renderer/todo_drawer/mod.rs`, delete the `current` lookup and the block that pushes the spaces and truncated text in `heading`. Make `header` immutable and return the `list_drawer::Header` directly.
- Remove the `MIN_FOLDED_TEXT` constant, and the imports left unused (`super::hud::truncate`, `TodoState`, and `Span` if nothing else uses them). Let clippy decide; `Style` is still used at line 397.
- Rewrite the module doc so it no longer says the folded header shows the item in progress. Folded, the drawer is its header alone, the same header the open drawer shows. Fix the `heading` doc comment ("with the item in progress when folded") the same way.
- In `docs/cli.md` line 237, change "fold it to one row (which then shows the item in progress)" to "fold it to its header row".

The open (expanded) view does not change: none of its code paths touch that branch.

## Tests

- Update `a_click_on_the_header_folds_the_drawer_to_one_row` in `renderer/todo_drawer/tests.rs`. It now asserts the opposite: the folded header row does not contain "Write the lexer", and the row under it is still the `├` rule. Keep the edit in place, because the file is at 475 lines and the 500-line limit is close.
- Add a new module `renderer/tests/todo_drawer_folded.rs` and register it in `renderer/tests/mod.rs` next to `mod todo_drawer_hidden;`. Build it from `channels_app()`, and put an in-progress item such as "Chat views (channel + member panel): gap below the last message" plus a pending one in a list sent with `UiCommand::ForAgent`. Run it as a table over two chats and two front ends:
  - The chats are the channel's own chat (`SetActiveAgent("co")`, coordinator list) and a member's chat (`SetActiveAgent("wk")`, the worker's list, with `app.member_chat()` being `Some`).
  - The front ends are the terminal (defaults) and the desktop (`set_host_icons(true)` plus `set_list_pitch(ListPitch { cell: 18, gap: 9 })`, as in `todo_drawer/tests/pitch.rs`).
- For each case, render it open. Assert that the header row has no item text, and that the in-progress item shows on its own row under the header, so the expanded view is unchanged. Then call `app.toggle_todo_drawer()` and render again. Assert that the item text appears nowhere on screen, that the row right under the folded header is the `├` rule (no empty gap, no orphan rule), and that the folded header row matches the open one once the chevron and fold-toggle glyphs are normalized.
- Use the existing helpers in `renderer/tests/mod.rs` (`render_rows_sized` or `render_rows`). Find the header by its "active" count and its fold-toggle column, as `todo_drawer_header` in `renderer/tests/todos.rs` does. With hosted icons the glyphs may be blank, so the search must not depend on them.

## Shipping

Work on the current branch `aura/hide-collapsed-preview-row-above-input-rus426`, which is already named for this task. Add `repos/aura-harness/changelog.d/hide-collapsed-preview-row-above-input-rus426.md` with a `##### Changed` entry: a folded to-do drawer no longer previews the item in progress, and reads like the open drawer's header. From `repos/aura-harness`, run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` and `bash scripts/check_file_size.sh`, then `git_ship`.

RUS405 (gap below the last message) and RUS410 (older plans in chat) work in the chat body, not in `todo_drawer`. So no coordination is needed unless the merge queue reports a conflict.
