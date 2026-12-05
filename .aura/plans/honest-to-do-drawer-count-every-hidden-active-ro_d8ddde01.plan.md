---
name: 'Honest TO-DO drawer: count every hidden active row'
overview: Make the to-do drawer's collapsed view pick rows by priority (in progress, waiting on the user, then the rest) and make its `+N more` count every active row it leaves out, open merges and a scrolled history included, so shown plus hidden always equals the header's active count.
created_at: 2026-12-04T21:38:57Z
author: 29b16455576e45da07ddd51540a82aba358ac9859c8f64fabab0cfed552347b7
model: claude/claude-opus-5-5
machine: aura-rus404-29b1
todos:
- id: start
  content: git_start_task for the to-do drawer fix
  status: pending
- id: needs-you
  content: Add NEEDS_YOU marker, needs_you_content and waits_on_user to TodoView; use it in aura-app shown_content
  status: pending
- id: pick
  content: Replace fit's contiguous window with the ranked pick (anchor, history, needs-user, rest)
  status: pending
- id: count
  content: Count every active entry left out (open items and open merges) in fit_drawer, history open or folded, and return first_hidden
  status: pending
- id: reveal
  content: Record first_hidden in Drawn and start load_more_todos' window there
  status: pending
- id: docs
  content: Update the drawer and fit module docs for the priority and the count
  status: pending
- id: tests
  content: Add fit unit tests, the todo_drawer_hidden render tests and the aura-ui test; update the opened-history test
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, the crates' tests, desktop todo tests and the file-size check
  status: pending
- id: ship
  content: Write the changelog fragment and git_ship
  status: pending
---

# Honest TO-DO drawer: count every hidden active row

Make the to-do drawer's collapsed view pick rows by priority (in progress, waiting on the user, then the rest) and make its `+N more` count every active row it leaves out, open merges and a scrolled history included, so shown plus hidden always equals the header's active count.

## Todos

- [ ] git_start_task for the to-do drawer fix
- [ ] Add NEEDS_YOU marker, needs_you_content and waits_on_user to TodoView; use it in aura-app shown_content
- [ ] Replace fit's contiguous window with the ranked pick (anchor, history, needs-user, rest)
- [ ] Count every active entry left out (open items and open merges) in fit_drawer, history open or folded, and return first_hidden
- [ ] Record first_hidden in Drawn and start load_more_todos' window there
- [ ] Update the drawer and fit module docs for the priority and the count
- [ ] Add fit unit tests, the todo_drawer_hidden render tests and the aura-ui test; update the opened-history test
- [ ] Run fmt, clippy -D warnings, the crates' tests, desktop todo tests and the file-size check
- [ ] Write the changelog fragment and git_ship

<!-- end of generated header: edit below -->

## Where the panel decides what it shows

Terminal and desktop draw the same drawer from `crates/ui/aura-ui-terminal/src/renderer/todo_drawer/` (paths below are under `repos/aura-harness/`). `rows::entries` lists the open to-dos, places the open merges among them (after the item shipped with their branch, else at the end), then the "Finished to-dos" row. `rows/fit.rs::fit_drawer` picks which entries fit and returns `hidden`, which `heading()` in `todo_drawer/mod.rs` turns into the header's `+N more` (`Toggle::More`). The header's "N active" comes from `rows::count_spans` and counts open to-dos plus open merges.

The uploaded screenshots are not in this workspace, so the exact path the user hit is inferred from the code. Three gaps each let rows disappear with no hint:

- `fit_drawer` counts only `Entry::Open` rows it left out. Open merges are part of "N active" but are never counted when hidden.
- When the history is open the window scrolls, and `fit_drawer` sets `hidden = 0` outright. The open rows above the window (the history opens scrolled to its own row) vanish silently; the test `an_opened_history_lists_its_items_even_under_four_open_ones` even asserts that no `more` shows.
- The default window is one contiguous range that starts at the item in progress and grows forward first. With needs-user items listed before the in-progress one and a merge after it, the merge takes the room and the needs-user items are the ones dropped. A click on `+N more` then starts the expanded window at the same first row (`load_more_todos` sets `history_scroll = drawn.first`), so the rows hidden above stay out of view while the slot switches to `less`: the hint is gone and the rows still hidden. This matches the user's sequence of "+3 more" then nothing.

## What changes

**Knowing which items wait on the user.** `TodoView` has no needs-user field; `aura-app`'s `hud::shown_content` appends ` (needs you: …)` to the content, and every `SetTodos` goes through `todo_views`. Decision: keep that one source and name it, rather than add a field that would break about 50 struct literals across three crates and other agents' open branches. In `crates/ui/aura-ui/src/events/views/hud.rs` add a private `NEEDS_YOU` marker, `TodoView::needs_you_content(content, what) -> String` and `TodoView::waits_on_user(&self) -> bool` (open and carrying the marker), with a unit test. `aura-app/src/event_loop/hud.rs::shown_content` calls `needs_you_content`, so its existing test still reads `x (needs you: restart the hub)`.

**Picking rows by priority (`rows/fit.rs::fit`, history folded).** Replace the contiguous `window` with a ranked pick, displayed in list order:

- The first item in progress is the anchor and always shows, cut short if need be (no item in progress: the first item waiting on the user, else the first entry).
- The history row is reserved next when it fits beside the anchor, as today.
- Then items waiting on the user, in list order.
- Then everything else (pending items and open merges) in today's window order: after the anchor going down, then before it going up.
- Each candidate is taken if it fits in the room left and skipped otherwise.

Without needs-user items this picks exactly what the window picks now, so the existing `fit` tests keep their expectations.

**Counting what is left out.** Add an `is_active(entry)` helper (an `Open` item, or a `Merge` with `merge_is_open`) and compute `hidden` in `fit_drawer`'s default path as the active entries not in `shown`, whether the history is folded or open. `Fitted` also carries `first_hidden: Option<usize>`, the index of the first active entry left out. The loaded and maximized views (`fit_loaded`) keep their count of to-dos not yet loaded: they are scroll windows whose slot reads `less`, or that load the rest as you scroll.

**Making `+N more` reveal what it counts.** `app/todo_drawer/paging.rs`: `Drawn` gains `first_hidden`, passed through `note_todo_window` from `draw_rows` (and `None` from `forget_rows`). `load_more_todos` starts the expanded window at `first_hidden.min(drawn.first)`, so the hidden rows above the window come into view. Alt+M takes the same path.

Nothing new is drawn: the hint is the existing `+N more` button in the header (`list_drawer::Toggle::More`), so the panel stays compact and on the current tokens. Update the docs in `todo_drawer/mod.rs` and `fit.rs` to describe the priority and the count. `app/todo_drawer/mod.rs` (472 lines) and `renderer/todo_drawer/tests.rs` (472) stay as they are, apart from one changed assertion, so they remain under 500 lines.

## Tests

- `rows/tests.rs`: `fit` with a mix of needs-user items before the in-progress one, an open merge after it and the history row. The needs-user items win over the merge, and the pick is in list order. A table over room sizes checks that the shown active entries plus `hidden` equal the active entries.
- `rows/tests.rs`: an open merge left out is counted; an ended merge under the history is not.
- A new `renderer/tests/todo_drawer_hidden.rs` (registered in `renderer/tests/mod.rs`) reproduces the screenshot with `channels_app`/`send_queue` from `todo_drawer_merges.rs`. The coordinator chat has one item in progress, four waiting on the user and two open merges (7 active). Across a table of screen heights, the active rows on screen plus the header's `+N more` always make 7. At full height the four needs-user rows show ahead of the merges.
- Same file: with the history open, the header counts the open rows scrolled above, and a click on `+N more` brings the first of them into view.
- `renderer/todo_drawer/tests.rs`: `an_opened_history_lists_its_items_even_under_four_open_ones` now expects `+4 more` instead of no `more`.
- `aura-ui` `hud.rs`: a round trip of `needs_you_content`/`waits_on_user`, and a closed item does not count as waiting.

## Checks and shipping

From `repos/aura-harness`: `cargo fmt --all`, `cargo clippy -p aura-ui -p aura-ui-terminal -p aura-app -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui -p aura-ui-terminal`, `cargo test -p aura-app hud`, `cargo test -p aura-desktop todo` and `bash scripts/check_file_size.sh`. Add a changelog fragment in `repos/aura-harness/changelog.d/`, named after the branch `git_start_task` creates (a `### The to-do drawer counts every row it hides` entry under `##### Fixed`). Then `git_ship`.

## Risks

- Desktop pointer tests (`todo_show_less`, `fold_motion`, `todo_rows_open_agent`) read `+N more` from the header. Their lists have no merges or needs-user items and the history is folded, so their counts should not change. Run them to confirm.
- A history opened under open items now shows `+N more`, which changes what the header reads in that state. This is intended: it is the silent case the task asks to fix.
