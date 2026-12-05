---
name: 'Todo drawer: hover lights one header button'
overview: Hovering the to-do drawer's maximize button also lit the fold (minus) toggle, because the header hover ignored the maximize cell inside the header row. Exclude it, add a regression test, and ship through the merge queue.
created_at: 2026-12-04T15:22:51Z
author: 72e318c05a3243e9536caf8cf0f8770838a9feda4176e91f76dbee77a4c36adb
model: claude/claude-opus-5-5
machine: aura-rus355-72e3
todos:
- id: branch
  content: git_start_task for the hover fix
  status: pending
- id: fix
  content: Exclude the maximize cell from the header hover in app/todo_drawer/mod.rs hover_todo_drawer
  status: pending
- id: test
  content: Add regression test in renderer/todo_drawer/tests/maximize.rs (fails without the fix)
  status: pending
- id: changelog
  content: Add changelog.d entry under Fixed
  status: pending
- id: checks
  content: Run fmt, clippy, aura-ui-terminal tests and check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report cause plus queue entry id
  status: pending
---

# Todo drawer: hover lights one header button

Hovering the to-do drawer's maximize button also lit the fold (minus) toggle, because the header hover ignored the maximize cell inside the header row. Exclude it, add a regression test, and ship through the merge queue.

## Todos

- [ ] git_start_task for the hover fix
- [ ] Exclude the maximize cell from the header hover in app/todo_drawer/mod.rs hover_todo_drawer
- [ ] Add regression test in renderer/todo_drawer/tests/maximize.rs (fails without the fix)
- [ ] Add changelog.d entry under Fixed
- [ ] Run fmt, clippy, aura-ui-terminal tests and check_file_size.sh
- [ ] git_ship and report cause plus queue entry id

<!-- end of generated header: edit below -->

## What goes wrong

The desktop's "todo queue panel" is the terminal UI's to-do drawer (`crates/ui/aura-ui-terminal`), which the desktop paints from cells: an icon button is drawn lit when its cells carry the hover background (`aura-desktop/src/paint/brush/buttons.rs`). So the desktop just mirrors the terminal app's hover state.

In `crates/ui/aura-ui-terminal/src/app/todo_drawer/mod.rs`, `hover_todo_drawer` sets the header hover, which lights the fold toggle (`list_drawer::fold_button(!folded, app.todo_drawer_hovered())` in `renderer/todo_drawer/mod.rs`), with:

```rust
self.todo_drawer.hovered = on_header && !on_more;
```

The header rect spans the whole header row, and the maximize cell (`⤢`/`⤡`) lies inside it. Over the maximize button, `maximize_hovered` is true from `hover_todo_maximize`, and `hovered` is true too, since only `+N more` is excluded. Both buttons light. The cause is overlapping hit rects: the header-wide hover is not exclusive of the button cells inside it.

## The fix

Note the maximize hover first, then exclude it from the header hover, so exactly one of header (fold toggle), `+N more` and maximize is lit:

```rust
self.hover_todo_maximize(column, row);
let on_maximize = self.todo_drawer.maximize_hovered;
self.todo_drawer.hovered = on_header && !on_more && !on_maximize;
```

The `hover_todo_maximize` call moves from the end of the function to before the header line. Nothing else changes: clicks already try the maximize cell first. The header row still lights the toggle everywhere else on it, as `hovering_the_header_lights_its_toggle` expects. The change touches only the hover lines, not height or layout code, so it should not collide with the member adding animated expand/collapse height.

## Other paired header buttons

I checked the other headers with more than one button. The chat, side and sandbox bars use one exclusive `HoverTarget` enum (`ExpandChat`, `ExpandSide`, `SideScope`). The queue panel uses one `QueueSpot` enum. The channel queue uses `HoverTarget` as well. The bench panel's fold button is never lit. Only the to-do drawer kept separate booleans with a header-wide rect, so it is the only place with this bug.

## Regression test

Add `hovering_a_header_button_lights_only_that_button` to `crates/ui/aura-ui-terminal/src/renderer/todo_drawer/tests/maximize.rs`. That file has 176 lines, so it stays well under 500, and it already has the `button` and `press` helpers. The test runs on a 60-item `open_list` and checks three positions:

- Moving over `⤢`: `todo_maximize_hovered()` is true and `todo_drawer_hovered()` is false. This fails without the fix.
- Moving over the fold toggle (the `Icon::Subtract.fallback()` glyph right of `⤢`): `todo_drawer_hovered()` is true and `todo_maximize_hovered()` is false.
- Moving over `▾` lights the toggle only. This is the existing behaviour.

Add a changelog entry at `repos/aura-harness/changelog.d/todo-queue-expand-and-minus-hover-togeth-rus355.md` under `##### Fixed`.

## Checks and ship

From `repos/aura-harness`, run these:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal todo_drawer`, then the whole crate's tests
- `bash scripts/check_file_size.sh`

Then call `git_ship`, and report the cause and the queue entry id to COO2 when the queue reports that it landed.
