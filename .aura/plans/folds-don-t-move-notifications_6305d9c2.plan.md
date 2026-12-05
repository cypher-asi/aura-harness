---
name: Folds don't move notifications
overview: Keep the notice under the lowest right panel out of the desktop's fold motion, so a fold or unfold above it moves only the list's rows. A desktop test checks that the notice's painted quads stay the same through a fold and an unfold.
created_at: 2026-12-04T18:51:39Z
author: 7bc0ab275207bafed3b986f6e9da77c8e383d0fb90f8c6a6bcc7b7f8f527368c
model: claude/claude-opus-5-5
machine: aura-rus383-7bc0
todos:
- id: branch
  content: git_start_task for the fix branch
  status: pending
- id: test-first
  content: Write notice_folds.rs (fold and unfold keep the notice's quads) and confirm it fails
  status: pending
- id: getter
  content: Add App::notice_area() in aura-ui-terminal app/areas.rs
  status: pending
- id: region
  content: End ListFold's moving rows above the notice in shell/pointer/fold/mod.rs
  status: pending
- id: floor
  content: Add Fold.notice and clip moved/going quads above it in paint/fold.rs, with a unit test
  status: pending
- id: docs
  content: Update COLLAPSIBLES.md and add the changelog.d fragment
  status: pending
- id: checks
  content: Run tests, fmt, clippy -D warnings and check_file_size.sh
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Folds don't move notifications

Keep the notice under the lowest right panel out of the desktop's fold motion, so a fold or unfold above it moves only the list's rows. A desktop test checks that the notice's painted quads stay the same through a fold and an unfold.

## Todos

- [ ] git_start_task for the fix branch
- [ ] Write notice_folds.rs (fold and unfold keep the notice's quads) and confirm it fails
- [ ] Add App::notice_area() in aura-ui-terminal app/areas.rs
- [ ] End ListFold's moving rows above the notice in shell/pointer/fold/mod.rs
- [ ] Add Fold.notice and clip moved/going quads above it in paint/fold.rs, with a unit test
- [ ] Update COLLAPSIBLES.md and add the changelog.d fragment
- [ ] Run tests, fmt, clippy -D warnings and check_file_size.sh
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## What the notification is and why it moves

The notification that can sit under right-panel rows is the notice band. `renderer/hud/notice.rs` in aura-ui-terminal draws the lowest right panel's bottom border higher up and puts the notice's box in the rows under it. That area (raised border plus box) is recorded with `App::set_notice_area`. Its place depends only on the panel's rectangle (`split_right_column`, `max_rows`), not on what the list holds, so the terminal UI never moves it. The terminal UI draws whole cells, and every fold there switches at once.

The desktop is different. Since RUS375's one-fold-motion change, a click that folds a row starts `ListFold` (`shell/pointer/fold/mod.rs`). Its `region()` makes every row of the panel move, from under the title bar down to the panel's own bottom border, and that includes the notice's raised border and box rows. `paint::fold::apply` then moves every scene quad on those rows, including the notice's (it runs after the `top` layer, where a notice drawn over a list band is painted). Inside a band, rows past the list's last drawn item have no height and sit at `drawn_end` (`paint/bands/rows.rs`). That spot follows the list's length, so the notice's rows match up with "rows" whose position changes as the list grows or shrinks. The notice gets shifted or clipped through the motion, and settles back when it ends. In short, the fold motion treats the notice as part of the rows it moves.

Keyboard folds and context-menu Collapse/Expand switch at once and never start the motion (see `COLLAPSIBLES.md`), so they already leave the notice in place. The fix goes in the one region that every fold motion uses, so it applies whatever started the fold.

## The fix (desktop, plus one getter in the terminal UI)

- In aura-ui-terminal `app/areas.rs`, add a public `#[must_use] pub const fn notice_area(&self) -> Option<Rect>`. It returns the area `render_notice` recorded for the last frame: the raised border and the box, or `None` while the band is closed.
- In aura-desktop `shell/pointer/fold/mod.rs`, `region()` ends the moving rows at the notice's top row. It does this when `notice_area()` overlaps the panel's columns and its top row falls inside `head..end`. `ListFold` keeps that row and passes it on in `view()`. Update the module doc to say the rows stop above a notice under them.
- In aura-desktop `paint/fold.rs`, add `pub notice: Option<u16>` to `Fold`: the grid row where the notice starts. In `apply`, compute that row's plain grid top in window pixels (`grid_origin` plus the row times the cell height, rounded, as `bands::row_top` does). Cut every moved quad and every quad that is going away so it stays above that line, using a small `Place::above(floor)` that narrows the existing clip. This covers a band's stretched rows, which can reach a few pixels past the notice's grid top. Without the cut, rows going away (which are appended after the notice's layer) could be drawn over its border. Keep the comments short: the file is at 458 lines and must stay under 500.
- Add `notice: None` wherever `paint/fold_tests.rs` builds a `Fold`.

The notice's own quads lie on grid rows at or below the new end. `Lines::row_of` therefore places them in no moving row, and they are painted exactly where the frame put them.

## Tests

- New module `shell/pointer/tests/notice_folds.rs`, registered in `tests/mod.rs`. Make `channel` and `channel_stage` in `side_folds.rs` `pub(super)` and reuse them. Set up MEMBERS with a short list (`channel(2)`) so nothing of the list sits under the notice. Post a notice with `stage.shell.copied(n, Ok(()))`, call `settle_notification()`, then draw. Check that `notice_area()` is `Some` and lies in the MEMBERS panel's columns, below its rows. Read the notice's painted quads: every scene quad whose centre is inside the notice area's pixel rectangle, as sorted `(x, y, w, h, color, u, v)` tuples. Click ARCHIVED to open it, and assert the quads are identical before the click, as it lands, a third of `FOLD` in and after `FOLD`. Assert that the fold motion was running part way through, so the rows really moved. Click ARCHIVED again to close it and check the same four moments. Before writing the fix, run the test once to confirm it fails.
- `paint/fold_tests.rs`: add a unit test that a fold with `notice: Some(row)` paints no moved or going quad below that row's top, while the same fold without it does.

## Checks

Run from `repos/aura-harness`:

- `cargo test -p aura-desktop --lib notice_folds` and `cargo test -p aura-desktop --lib fold`
- `cargo test -p aura-desktop` and `cargo test -p aura-ui-terminal`
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `bash scripts/check_file_size.sh`

## Docs and changelog

- `crates/ui/aura-ui-terminal/COLLAPSIBLES.md`, "The one fold motion": add one sentence saying the rows a fold moves stop above the notice under the lowest right panel, which stays where it is. Add the new test to the Tests list.
- `repos/aura-harness/changelog.d/folds-don-t-move-notifications-rus383.md`, a "Fixed" entry in the format of the existing fragments.

## Decisions

- The terminal UI needs no change: its notice is placed from the panel's rectangle, and its folds switch at once. The only addition there is the read-only `notice_area()` getter.
- Keyboard and menu folds start no motion in the desktop, so they need no separate path. The fix sits in `region()`, which every fold motion uses. The test drives the mouse fold, the only source that moved the notice.
- Stay clear of RUS376's tab rename and RUS381's code column: nothing in the panel tab row or the row layout changes.
