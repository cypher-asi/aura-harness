---
name: Chat keeps a minimum height with docked lists open
overview: Give the Chat panel a floor of four text rows in the Chat column's layout, so the to-do drawer, queue, benchmark panel, plan bar and input give up rows before the chat does. Both the terminal and the desktop get this because the desktop lays its chat out on the terminal UI's grid. Tests at 16 to 24 terminal rows and in a 900x330 desktop window would fail on the old code.
created_at: 2026-12-05T23:07:49Z
author: a69e6d73b2fbed672a694271374d1302a53c2dd59af451b0b969af42a34c2066
model: claude/claude-opus-5-5
machine: aura-rus505-a69e
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: layout
  content: Move the Chat column split into renderer/column_rows.rs with the chat floor, header::full_height and the exported MIN_CHAT_ROWS
  status: pending
- id: queue
  content: Stop queue_panel counting an entry it can't draw when only its header fits
  status: pending
- id: tui-tests
  content: Add renderer/tests/chat_floor.rs and tighten input_with_drawer.rs
  status: pending
- id: desktop-tests
  content: Add aura-desktop shell/pointer/tests/small_window.rs at 900x330 for the drawer, the queue and both
  status: pending
- id: docs
  content: Add a short-screens note to STYLEGUIDE.md and a changelog.d entry
  status: pending
- id: checks
  content: Run fmt, clippy, the tests for both crates and check_file_size.sh, then fix any fallout
  status: pending
- id: ship
  content: Tell RUS494 about the queue_panel change, then git_ship and report to COO2
  status: pending
---

# Chat keeps a minimum height with docked lists open

Give the Chat panel a floor of four text rows in the Chat column's layout, so the to-do drawer, queue, benchmark panel, plan bar and input give up rows before the chat does. Both the terminal and the desktop get this because the desktop lays its chat out on the terminal UI's grid. Tests at 16 to 24 terminal rows and in a 900x330 desktop window would fail on the old code.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Move the Chat column split into renderer/column_rows.rs with the chat floor, header::full_height and the exported MIN_CHAT_ROWS
- [ ] Stop queue_panel counting an entry it can't draw when only its header fits
- [ ] Add renderer/tests/chat_floor.rs and tighten input_with_drawer.rs
- [ ] Add aura-desktop shell/pointer/tests/small_window.rs at 900x330 for the drawer, the queue and both
- [ ] Add a short-screens note to STYLEGUIDE.md and a changelog.d entry
- [ ] Run fmt, clippy, the tests for both crates and check_file_size.sh, then fix any fallout
- [ ] Tell RUS494 about the queue_panel change, then git_ship and report to COO2

<!-- end of generated header: edit below -->

## How it works today

The Chat column's rows on Home are split in `chat_column_rows` in `crates/ui/aura-ui-terminal/src/renderer/mod.rs`. It sets aside 3 rows for the chat panel, plus the footer and the input's first row and box. Then it hands out what is left: the queue first, then the benchmark panel, the plan bar, the input's extra rows and the to-do drawer last. The drawer is therefore the first to go short.

The bug is in that "3". It is the chat **panel's** height, not its text. A panel shorter than 6 rows gets a 1-row header bar (`header::split`), and its body block takes a top and a bottom border. That leaves 0 text rows, so `render_body_block` returns `None` and the chat is neither drawn nor scrollable.

The desktop has the same problem. It lays the native chat out in the grid body the terminal UI hands over (`HostedChat::body`). At 900x330 the grid is about 15 rows, and the chat body there is empty too. The fix belongs in the shared layout, and the desktop only needs tests.

## The fix: a floor of chat text rows

- I'll add a new module, `renderer/column_rows.rs`, and move `chat_column_rows` and `shell_column_rows` into it out of `renderer/mod.rs`. That file has 478 lines and would pass the 500-line limit otherwise. The module doc records the design choice (see below).
- I'll add `pub const MIN_CHAT_ROWS: u16 = 4`, the chat's text rows. At the end of the chat, half of these are runway (`RUNWAY_SHARE`), so the last two lines still show and the rest scroll into view. I'll re-export it from `renderer` and from `lib.rs` next to `ROWS_UNDER_PANELS`, so the desktop tests can use it.
- The floor is the full header bar plus the 2 body border rows plus `MIN_CHAT_ROWS`. I'll add `pub(super) const fn full_height(hosted: bool) -> u16` to `renderer/header/mod.rs` (3 rows framed, 2 hosted) and have `split` use it, so the file stays under 500 lines. A floor of at least 6 rows also means the panel always gets its full bar.
- `chat_column_rows` will subtract the floor in place of the 3. It does this through a small `chat_floor(app)` function. The order in which the lists give up rows stays the same: drawer first, queue last.
- `Constraint::Min(3)` becomes a named `CHAT_LEAST`. It still applies when the screen is too short even for the floor.
- **One exception:** a maximized drawer that is shown (`todo_drawer_shown() && todo_drawer_maximized()`) keeps the old reserve. Maximizing is the user's own choice to cover the chat (`app/todo_drawer/maximize.rs`), and `todo_drawer/tests/maximize.rs` depends on it.

The floor only matters once the lists would eat into it. At normal sizes nothing changes. For example, at 40 rows a first-view queue (12 rows) plus the drawer still leaves the chat about 14 rows.

## The queue's header with no room for entries

With the floor in place, a short screen often leaves the queue just its header and border. In that case `queue_panel::render` still counts one entry as shown (`room.max(1)`) but draws none, so `+N more` comes out one too low. I'll set `shown` to 0 when `inner.height <= 1`. This file is on the zui allowlist (batch 7), so I'll tell RUS494 exactly what changed. The to-do drawer already handles being cut short, because it has always been the first to give up rows.

## Decision: shrink, in the existing order

The docked lists shrink rather than fold or scroll the chat. Every list already copes with a short area: it shows fewer rows behind `+N more`, then only its header, then nothing. That matches what STYLEGUIDE.md already says, that the panels under the chat give up rows before the chat does. I'll record this in the `column_rows.rs` module doc. I'll also add a short "Short screens" bullet under the Spacing/Padding notes in `crates/ui/aura-ui-terminal/STYLEGUIDE.md`.

## Tests

**Terminal**

I'll add `renderer/tests/chat_floor.rs` and register it in `renderer/tests/mod.rs`. It uses a table over three things:

- heights of 16, 18, 20 and 24 rows at 120 columns;
- which lists are open: the drawer (30 to-dos), the queue (5 entries), or both;
- framed terminal or desktop-like (`set_host_chrome(true)`, `set_host_icons(true)`, `ListPitch { cell: 18, gap: 9 }`).

The chat has 40 notes. Each case checks four things:

- `app.areas.chat_text` exists and is at least `MIN_CHAT_ROWS` tall. This fails on the old code.
- `app.scroll_up(3)` changes the chat rows that are drawn, so the chat really scrolls.
- With one list open, its header (`TO-DO` or `N queued`) is still drawn, so the list gives up rows but not its place.
- At 50 rows with 3 to-dos and 3 queued entries, every to-do and entry is drawn and there is no `+N more`, so normal sizes are unchanged.

I'll also tighten `renderer/tests/input_with_drawer.rs`. Its "a short screen may leave the chat no body" allowance goes, and it will require the full bleed with the drawer open as well.

**Desktop**

I'll add `src/shell/pointer/tests/small_window.rs` and register it in `shell/pointer/tests/mod.rs`. It builds on `native_edges::with_notes`, adds a 5-entry `SetQueue` where needed, and resizes the window to `Size::new(900.0, 330.0)`. Cases are the drawer, the queue, and both. Each checks four things:

- `tui.chat_view()` is handed over and its `body.height >= aura_ui_terminal::MIN_CHAT_ROWS`. On the old code there is no body, so this fails.
- The painter's chat body, `painter.chat().body()`, is at least `MIN_CHAT_ROWS` cells tall in pixels.
- A real wheel over the middle of the body (`shell.wheel(MouseScrollDelta::LineDelta(0.0, 3.0), now)`) leaves `following` false. If the wheel turns out not to reach the chat in a test, I'll fall back to `scroll_chat_rows`, as `native_sent_scroll.rs` does.
- At the default 1320x860 window, all three to-dos and all queue entries are drawn and there is no `+N more`.

## What could go wrong

Many terminal tests run at 30 rows. Any that open a large list together with something else may now see the list cut shorter, for example an expanded queue that wants 23 rows when only 17 are left. Where a failing test is about something other than the chat's height, I'll make its screen taller rather than weaken its assertions, and list those tests in the report.

Checks, run from `repos/aura-harness`:

- `cargo fmt`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`, including the `zui_only` test in `tests/it`
- `bash scripts/check_file_size.sh`

The changelog entry is `repos/aura-harness/changelog.d/<branch-tail>.md`, under `##### Fixed`.
