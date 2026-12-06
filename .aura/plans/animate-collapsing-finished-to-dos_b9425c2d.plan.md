---
name: Animate collapsing Finished to-dos
overview: Make the to-do drawer's "Finished to-dos" row fold shut on the desktop the same way it opens. To do that, the drawer records the row as a collapsible, and a fold clicked again mid-motion plays back from where it is instead of jumping. Tests run on the stage's made-up clock.
created_at: 2026-12-05T06:22:26Z
author: 2d10edc8db785026e9964a1e2ab0607b6db3d6d7f4e20f0b55d3924b716bca2b
model: claude/claude-opus-5-5
machine: aura-rus458-2d10
todos:
- id: repro-tests
  content: 'Add desktop history_folds.rs: open/close smooth, chevron frames, mirrored border, short and long lists'
  status: pending
- id: record-history
  content: Record the Finished to-dos row as a drawer FoldControl in todo_drawer/mod.rs, with a terminal folds.rs test
  status: pending
- id: motion-reversed
  content: Add FoldMotion::reversed in aura-ui design.rs with a unit test
  status: pending
- id: resume-fold
  content: ListFold::reverses + follow_press/turn resume on the reversed motion; chat ride travel scaled by ahead
  status: pending
- id: reverse-tests
  content: Add mid-fold reversal tests both ways in history_folds.rs and a ride.rs case
  status: pending
- id: docs-changelog
  content: Update COLLAPSIBLES.md and STYLEGUIDE.md; add the changelog.d entry
  status: pending
- id: checks-ship
  content: Run fmt, clippy -D warnings, crate tests and check_file_size.sh; ship with git_ship
  status: pending
---

# Animate collapsing Finished to-dos

Make the to-do drawer's "Finished to-dos" row fold shut on the desktop the same way it opens. To do that, the drawer records the row as a collapsible, and a fold clicked again mid-motion plays back from where it is instead of jumping. Tests run on the stage's made-up clock.

## Todos

- [ ] Add desktop history_folds.rs: open/close smooth, chevron frames, mirrored border, short and long lists
- [ ] Record the Finished to-dos row as a drawer FoldControl in todo_drawer/mod.rs, with a terminal folds.rs test
- [ ] Add FoldMotion::reversed in aura-ui design.rs with a unit test
- [ ] ListFold::reverses + follow_press/turn resume on the reversed motion; chat ride travel scaled by ahead
- [ ] Add mid-fold reversal tests both ways in history_folds.rs and a ride.rs case
- [ ] Update COLLAPSIBLES.md and STYLEGUIDE.md; add the changelog.d entry
- [ ] Run fmt, clippy -D warnings, crate tests and check_file_size.sh; ship with git_ship

<!-- end of generated header: edit below -->

## How it works today

Only the desktop app animates folds. The terminal UI draws whole cells, so every fold there switches at once in both directions (see `crates/ui/aura-ui-terminal/COLLAPSIBLES.md`). The terminal already behaves the same both ways, so the terminal-side work is the shared record described below.

On the desktop, `crates/surface/aura-desktop/src/shell/pointer/turn.rs` watches each press. After the next draw, `follow_press` decides which rows move. There are two ways to start a fold:

- **Recorded.** A collapsible the renderer recorded as a `FoldControl` changed its `FoldExtent`. Its anchor and the row it was on give the fold its exact rows.
- **Chevron.** Nothing recorded it, so `flipped()` searches the grid for an arrow that turned the other way. When the list grows or shrinks upward, which every chat-column drawer does, it looks for that arrow on other rows in the same column.

The drawer header (fold, `+N more`, `less`, maximize) is recorded by `list_drawer::Header::draw`. The "Finished to-dos" row is not, so it relies on the chevron search. Closing it moves the history row down while the drawer shrinks from the top. That search is fragile in this direction. For example, the header's own `▾` sits in the same icon column and can land on the pressed row, in which case `flipped()` skips the row and finds nothing. The rows then snap. The existing test `chat_folds.rs` opens Finished to-dos but never closes it.

There is a second gap. `follow_press` always starts a new fold at progress 0, measured from the end state of the grid. A press while a fold is still running therefore throws the rows to the far end before moving them back. The chevron alone handles this, through the turn that is `under_way`.

## Step 1: Reproduce with tests on the made-up clock

Add `crates/surface/aura-desktop/src/shell/pointer/tests/history_folds.rs` and register it in `tests/mod.rs`. The stage's `now` is a fake clock, and `hold_real_time` (`hold_loading_waits`) already keeps the terminal UI's own waits still. No sleeps are needed. The tests use two stages:

- A short list: three open items and one done, like `drawer_columns::todos()`.
- A channel-like long list: two open items with assignees and about eight finished ones. It caps the drawer at `MAX_TODO_ROWS`, so the opened history starts the window at its own row. This is the screenshot's case.

For each stage, the tests click the label to open and then to close, using `fold_motion::fold_at` + `assert_smooth` with `pane_area(Pane::Chat)`. They then check that:

- The closing chevron reads `[rest open, turned 90, turned 26, rest closed]`, using the `chat_folds` helpers (`fold`, `face`, `turned`, `rest`, made `pub(super)`).
- Closing mirrors opening on the drawer's top border, read with `drawer_push::border` (made `pub(super)`). At 0, FOLD/3, 2·FOLD/3 and FOLD, the opening and closing borders add up to the sum of the two rest positions, within 1–2 px. Both are done at FOLD (`turning.motion()` is `None`), and the end state equals the border before it opened.

Run these first. If the only failure is "nothing moved" or "jumped" on close, Step 2 fixes it. If a fold is built but painted wrong, step into `ListFold::build` / `paint::fold::pairs`, where the band's hidden rows must match. Fix it there and say so in the report.

## Step 2: Record "Finished to-dos" as a collapsible

In `crates/ui/aura-ui-terminal/src/renderer/todo_drawer/mod.rs`, `Drawn` keeps the history entry's `open` flag. After `app.set_todo_history_row(drawn.history)`, call `list_drawer::note_drawer_hit(app, rows::HISTORY, (row, row), FoldExtent::of(open))` for the drawn row. This gives the key `FoldKey::new("drawer", "Finished to-dos", 0)`, with hit and anchor on its row. The desktop then takes the Recorded path. `changed_control` gives the exact new anchor and the old row, both opening and closing, and the chevron still turns through `flipped`. The extent is the drawn `open`, not `history_open`, because a list with nothing open always shows its history.

The file is at 466 lines, so the change stays at a few lines. If it would pass 500, move `Drawn` into its own `drawn.rs`.

Add a terminal test in `renderer/todo_drawer/tests/folds.rs`. With `three_todos()`, the history row's control reads `Folded`. A click makes it `Open`, with the same key and the anchor on the history row's new line. A second click makes it `Folded` again.

## Step 3: A fold clicked again mid-motion plays back from where it is

- In `crates/ui/aura-ui/src/design.rs`, add `FoldMotion::reversed(self, now) -> Self`. It moves the start back so the new motion's progress at `now` is `1 - self.progress(now)`, on the same curve: `elapsed = FOLD.mul_f32(1.0 - p.cbrt())`, with `now.checked_sub(elapsed).unwrap_or(now)`. Rows end up where the running fold has them, and the reverse never runs longer than FOLD. Test: for every 10 ms, `reversed(t).progress(t) + progress(t) ≈ 1`, it rises to 1, and it stops by `t + FOLD`.
- `ListFold` (`shell/pointer/fold/mod.rs`) keeps the row keys `build` already computes, before and after. Add `ListFold::reverses(&self, running: &ListFold)`: it is true when the columns and rows match and the before and after keys are swapped. Chevrons and spinners are already normalised by `row_key`.
- In `turn.rs` `follow_press`, a new fold that `reverses` the one still running takes `running_motion.reversed(now)` instead of `FoldMotion::starting(now)`. A turn `under_way` on the same cell now runs from its rest angle on that same reversed motion, instead of from its current angle on a fresh one. This keeps the chevron and the rows on one clock.
- The native chat rides the drawer's border. In `chat/paint/ride.rs` `travel_of`, the measured travel is divided by `edge.ahead` when that is above about 0.01. On a normal fold, ahead is 1 on the first frame, so nothing changes. On a resumed fold, the chat starts where it was painted. Add a case to `chat/paint/ride/tests.rs`. Also confirm that `self.shown` holds the painted, shifted tops.

Add tests to `history_folds.rs`: open, then at FOLD/3 press the history row where the grid now has it (`label_cell`). As that click lands, the border and the chevron are within 1 px / the same glyph of the frame before. A third of FOLD later they are between that point and the closed rest. They settle closed by FOLD after the press. Run the same check the other way (close, then reopen mid-way).

## Docs, changelog and checks

- In `COLLAPSIBLES.md`, the To-do drawer row lists "Finished to-dos" as Recorded, with the new tests and a note that a fold clicked again mid-motion plays back from where it is. Add one line to the "Fold motion" note in `STYLEGUIDE.md` saying the same.
- Add a changelog entry `repos/aura-harness/changelog.d/<branch last segment>.md` with `##### Fixed`. The text: collapsing Finished to-dos now shrinks the drawer and closes its rows on the same motion as opening, and clicking again mid-way turns back from where it is.
- From `repos/aura-harness`, run:
  - `cargo fmt`
  - `cargo clippy -p aura-ui -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
  - `cargo test -p aura-ui design::`
  - `cargo test -p aura-ui-terminal todo_drawer`
  - `cargo test -p aura-desktop pointer::`
  - `cargo test -p aura-desktop chat::paint::ride`
  - `bash scripts/check_file_size.sh`

  Then ship with `git_ship`.

## Decisions

- **Terminal UI:** it keeps switching at once, as every fold there does by design. The shared work is the recorded collapsible, which the terminal draws and tests.
- **Keyboard (`Alt+H`, `/todos history`):** folds from the keyboard still switch at once everywhere, per COLLAPSIBLES.md.
- **Reversing:** a reversed fold continues from the mirrored point on the same ease-out curve, so the position is continuous and the reverse lasts at most FOLD. The chevron uses the same reversed motion.
- **Overlap with RUS457:** RUS457's `channel_queue_clear` flake fix is in other files. If the merge queue warns about a conflict, pull and resolve.
