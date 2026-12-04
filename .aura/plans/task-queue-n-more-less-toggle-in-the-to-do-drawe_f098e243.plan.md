---
name: 'Task queue: +N more / less toggle in the to-do drawer header'
overview: 'Once `+N more` has expanded the to-do drawer, a `less` button takes the same header cell: same position, width and style. Clicking it collapses the drawer, and it keeps working as todos are added or finish. The drawer is drawn once in `aura-ui-terminal`, so this covers agent chats, channels, member chats and the desktop with the native chat on or off.'
created_at: 2026-12-04T06:39:07Z
author: 8caa672d9390f39ef304dd6f8a0e76950fd17889c559d6b1c785be8d7517de59
model: claude/claude-opus-5-5
machine: aura-rus337-8caa
todos:
- id: branch
  content: Confirm the fresh task branch (git_start_task only if needed)
  status: pending
- id: toggle
  content: Add Toggle/LESS to list_drawer::Header; queue panel passes Toggle::More
  status: pending
- id: app
  content: 'paging.rs: todo_shows_less, todo_less_width_of, toggle_todo_more; drop Show less row state; pointer tuple uses more_hovered'
  status: pending
- id: render
  content: 'todo_drawer renderer: Less in header_line, remove Entry::ShowLess, load_while_expanded'
  status: pending
- id: tests-term
  content: Rewrite todo_drawer/tests/show_less.rs; update paging, list_drawer and channel_todo_drawer_agents tests
  status: pending
- id: tests-desktop
  content: Update desktop todo_show_less.rs, todo_rows_open_agent.rs and support.rs helper
  status: pending
- id: docs
  content: Update module docs, STYLEGUIDE.md and add changelog.d entry
  status: pending
- id: verify
  content: fmt, clippy -D warnings, tests for both crates, check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report to COO2 with merge queue notes
  status: pending
---

# Task queue: +N more / less toggle in the to-do drawer header

Once `+N more` has expanded the to-do drawer, a `less` button takes the same header cell: same position, width and style. Clicking it collapses the drawer, and it keeps working as todos are added or finish. The drawer is drawn once in `aura-ui-terminal`, so this covers agent chats, channels, member chats and the desktop with the native chat on or off.

## Todos

- [ ] Confirm the fresh task branch (git_start_task only if needed)
- [ ] Add Toggle/LESS to list_drawer::Header; queue panel passes Toggle::More
- [ ] paging.rs: todo_shows_less, todo_less_width_of, toggle_todo_more; drop Show less row state; pointer tuple uses more_hovered
- [ ] todo_drawer renderer: Less in header_line, remove Entry::ShowLess, load_while_expanded
- [ ] Rewrite todo_drawer/tests/show_less.rs; update paging, list_drawer and channel_todo_drawer_agents tests
- [ ] Update desktop todo_show_less.rs, todo_rows_open_agent.rs and support.rs helper
- [ ] Update module docs, STYLEGUIDE.md and add changelog.d entry
- [ ] fmt, clippy -D warnings, tests for both crates, check_file_size.sh
- [ ] git_ship and report to COO2 with merge queue notes

<!-- end of generated header: edit below -->

## How it works today

The TO-DO list above the chat input is the to-do drawer. Its renderer lives in `crates/ui/aura-ui-terminal/src/renderer/todo_drawer/` and its state in `src/app/todo_drawer/`. It draws its header with the shared list-drawer header, `list_drawer::Header` in `renderer/list_drawer/mod.rs`. That header puts `+N more` as a small button to the right of the counts, just before the maximize and fold buttons. A click on it (or `Alt+M`) calls `App::load_more_todos` in `app/todo_drawer/paging.rs`. The drawer then lists the loaded items in a scrolling window of at most `MAX_LOADED_ROWS`.

The only way back is a `Show less` row (`Entry::ShowLess`) under the last loaded item. In a long list it sits at the bottom of a scrolled window, out of sight. So in practice there is no way back to the condensed view. The desktop (`crates/surface/aura-desktop`) draws the same terminal grid, and with `AURA_DESKTOP_NATIVE_CHAT` the native chat paints only the conversation body, so the drawer stays on the grid. One change here covers every place the list appears: agent chats, a channel's coordinator list, member chats and the desktop.

## The toggle in the header

`list_drawer` gains a small `Toggle` enum for the header's slot, plus a `LESS` constant ("less"):

```rust
pub(crate) enum Toggle {
    /// `+N more`: N items left out
    More(usize),
    /// `less`, centred in the columns `+N more` takes with this N
    Less(usize),
}
```

`Header.more` becomes `Option<(Toggle, bool)>`, and `Header::heading` builds the button from it. `Less(n)` is a `ButtonSize::Small` label button with `with_content_width(display_width(&more_label(n)))`, which centres `less` in exactly the columns `+N more` took. So the cell, width, padding, muted style and hover fill all match, and nothing to its left or right moves. `HeaderCells.more` stays the slot's cell, whichever label it holds. The queued-messages panel's call becomes `Toggle::More(hidden)`, and its behaviour does not change.

In `renderer/todo_drawer/mod.rs`, `header_line` picks the slot like this:

- Folded: no slot, as today.
- Expanded and not maximized (`App::todo_less_width_of()` returns `Some(n)`): `Toggle::Less(n)`.
- Otherwise: `Toggle::More(hidden)` while items are hidden. A maximized drawer keeps its `+N more` because it loads pages on its own.

`n` is the count the first view would hide: open items minus `Paging::default_open`, which is already stored when the first page loads, and at least 1. It follows todos that are added while the drawer is open, so the button keeps the width the `+N more` will have when it comes back.

## App state and clicks

These changes go in `app/todo_drawer/paging.rs`:

- `todo_shows_less()` is true while pages are loaded and the drawer is not maximized. `todo_less_width_of()` uses it, and so does `show_less_todos()`, which keeps backing `Alt+L`.
- `toggle_todo_more()` replaces the slot's direct `load_more_todos()` call: `if !self.show_less_todos() { self.load_more_todos(); }`. The `more_row` branch of `todo_drawer_mouse` in `app/todo_drawer/mod.rs` calls it. Because the cell stays put, the pointer stays on it and `less` is drawn lit, just as `+N more` was.
- The bottom row goes away: remove `click_todo_less`, `hover_todo_less`, `todo_less_hovered`, the `less_hovered` field and `Drawn.less`. `note_todo_window` loses its `less` parameter.
- `todo_drawer_pointer_state` swaps `less_hovered` for `more_hovered`. A pointer move onto the slot then triggers a redraw, so `less` and `+N more` both light up under the pointer.
- A `#[cfg(test)]` `todo_more_cell()` returns the slot's recorded `Rect`, so tests can check it never moves.

## The remaining pages while expanded

With `less` in the slot, a long list needs another way to load its later pages. `load_while_maximized` in the renderer becomes `load_while_expanded`. A maximized drawer behaves as before. An expanded drawer that isn't maximized also loads the next page when its last loaded open item is on screen (the existing `at_end` check), and asks for a redraw. Pages still load 20 at a time (`TODO_PAGE`), so even a list of hundreds is never laid out all at once. `Alt+M` still loads the next page.

## Removing the Show less row from the to-do drawer

In `renderer/todo_drawer/rows.rs`, remove `Entry::ShowLess`, its arms in `rows`, `entries` and `entry_lines`, and the `show_less_line` re-export. In `mod.rs`, remove the `ShowLess` arms in `draw_rows` and `Drawn::note`. `list_drawer::show_less_line` and `SHOW_LESS` stay, because the queued-messages panel still uses them.

## Keeping to scope

Only the to-do drawer's slot changes. The queued-messages panel keeps its own `Show less` row; the plan suggests moving it to the same header toggle as a follow-up. `ListHeading` and `Button` in `aura-ui-widgets` are left alone, because RUS333 and RUS330 are working there. The `list_drawer/mod.rs` change is additive, about 30 lines.

## Tests

Rewrite `renderer/todo_drawer/tests/show_less.rs`, keeping the file name to avoid churn in `mod` lists. It gets a small header-row click helper, because `less` could appear elsewhere on screen.

- **Same cell, both ways, repeatedly.** With eight open items, the header shows `+3 more`. A click on it turns that header row into the same row with ` +3 more ` replaced by `  less   `, and `todo_more_cell()` stays the same. A click on `less` brings back exactly the first screen. Do this three times.
- **Keys.** `Alt+M`, then `Alt+L`, then `Alt+M` give the same screens. A second `Alt+L` returns false.
- **The list changes while expanded.** Adding items keeps `less`, and its click shows the larger `+N more`. Finishing some items while more are open than the first view showed keeps `less`, and the toggle still works. Finishing down to a list that fits collapses with no slot. Growing it again brings `+N more` back, and that expands to `less`.
- **A long list.** With 60 items, after `+55 more`, `scroll_to_end` reaches `Item 59` with `less` in the header and `todo_loaded() == Some(60)`. A click on `less` gives the first screen.
- **Maximized.** No `less` shows and `show_less_todos()` is false.
- **Hover.** A move onto the slot asks for a redraw and sets `todo_more_hovered()`, both before and after expanding.

Update the tests that relied on the old behaviour:

- In `todo_drawer/tests/paging.rs`, the first test now expects `less` after the click and the rest loaded by scrolling, not `+35 more`.
- `list_drawer/tests.rs` uses `Toggle::More` and gains a test that `Toggle::Less(4)` takes the same cell as `More(4)` and reads `  less   `.
- `app/tests/channel_todo_drawer_agents.rs` (`test_the_drawers_controls_open_no_agent`) clicks the header's `less` instead of `Show less`.

On the desktop:

- Rewrite `shell/pointer/tests/todo_show_less.rs`: `+N more` → `less` in the same column → `+N more` → `less`, then `Alt+L`.
- Update `todo_rows_open_agent.rs` so the channel's `less` opens no agent.
- Add a `header_less` helper to `pointer/tests/support.rs` that finds `less` on the `TO-DO` header row.

## Docs and checks

Update the module docs in `renderer/todo_drawer/mod.rs`, `renderer/todo_drawer/rows.rs`, `renderer/list_drawer/mod.rs`, `app/todo_drawer/mod.rs` and `paging.rs`. Update the list-drawer and to-do-drawer paragraphs in `crates/ui/aura-ui-terminal/STYLEGUIDE.md`. Add `repos/aura-harness/changelog.d/task-queue-more-less-toggle-rus337.md`.

The work goes on the current branch, `aura/task-queue-more-less-toggle-rus337`, which was made for this task. Use `git_start_task` only if that branch turns out not to be fresh. Run these from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

Then ship with `git_ship` and report to COO2, including anything odd in the merge queue.

## Decisions

- **The header button replaces the bottom row** in the to-do drawer, so there is one control. `Alt+L` stays.
- **`less` is centred** in the width `+N more` had (`Button::with_content_width`), so the slot keeps its exact cell.
- **Later pages load as you scroll to the end** while expanded, since the slot now reads `less`.
- **The queued-messages panel is left as it is**, with the same header toggle suggested as a follow-up.
