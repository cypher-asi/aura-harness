---
name: BENCH first-line click goes to search
overview: Reproduce the desktop click on a BENCH row's first line landing on the search row, fix the layer that maps it wrong, cover it with desktop and terminal tests, and switch RUS375's benchmark fold test back to the first line.
created_at: 2026-12-04T18:31:21Z
author: 70136c39e757e8dc3473adfbd4f4e1ee34a1a27c16112ccf910377b5795a97a2
model: claude/claude-opus-5-5
machine: aura-rus380-7013
todos:
- id: branch
  content: Start the task branch, merge main, and merge RUS375's branch if fold_samples.rs is not on main
  status: pending
- id: repro
  content: Add failing desktop and terminal tests for a click on a BENCH item's first line, and log band and areas
  status: pending
- id: fix
  content: Fix the layer that maps the first line to the search row; add a unit test in that layer
  status: pending
- id: workflows
  content: Check WORKFLOWS' two-row list for the same bug and cover it if it shares the cause
  status: pending
- id: rus375
  content: Switch a_benchmark_folds_and_opens_with_the_one_motion back to clicking the first line
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, tests of aura-ui-terminal and aura-desktop, check_file_size.sh
  status: pending
- id: ship
  content: Write the changelog.d entry, git_ship, and report the cause and fix to COO2
  status: pending
---

# BENCH first-line click goes to search

Reproduce the desktop click on a BENCH row's first line landing on the search row, fix the layer that maps it wrong, cover it with desktop and terminal tests, and switch RUS375's benchmark fold test back to the first line.

## Todos

- [ ] Start the task branch, merge main, and merge RUS375's branch if fold_samples.rs is not on main
- [ ] Add failing desktop and terminal tests for a click on a BENCH item's first line, and log band and areas
- [ ] Fix the layer that maps the first line to the search row; add a unit test in that layer
- [ ] Check WORKFLOWS' two-row list for the same bug and cover it if it shares the cause
- [ ] Switch a_benchmark_folds_and_opens_with_the_one_motion back to clicking the first line
- [ ] Run fmt, clippy -D warnings, tests of aura-ui-terminal and aura-desktop, check_file_size.sh
- [ ] Write the changelog.d entry, git_ship, and report the cause and fix to COO2

<!-- end of generated header: edit below -->

## What the code does today

BENCH draws a one-row search row, then items two rows tall (`BENCH_ROWS`). The terminal UI lays this out in `render_bench` (`crates/ui/aura-ui-terminal/src/renderer/agents/bench/mod.rs`) through `split_search(app, (area, body), BENCH_ROWS, false)`. The search row is one grid row (`areas.list_search`). The items start on the next row (`bench.rows_area`). At the desktop's taller pitch, `App::list_items_headed` (`app/list_bands.rs`) records one band over the search row and the items. `Body::draw_rows` then shapes it through `shape_list_band`: the search row becomes `heads == [0]`, with `lead` set to the single-line height.

The desktop maps a pixel back to a grid cell in `cell_in_bands` (`crates/surface/aura-desktop/src/paint/bands.rs`) through `RowPitch` (`paint/bands/pitch.rs`). The terminal UI then hit-tests that cell. `list_search_mouse` and `on_list_search` take the search row. `bench_row_at` and `click_bench_row` (`app/apps/bench/list/mod.rs`) take the items.

From reading the code alone, every layer looks self-consistent. The search row is one row, `bench_row_at` starts at `rows_area.y`, and the band's lead math matches `cell_point`. So the cause has to be found by running the code. The existing tests never click item 0's first line in a real draw: `two_rows.rs` clicks items 1 and 2, and `list/tests.rs` sets the areas by hand. RUS375's `a_benchmark_folds_and_opens_with_the_one_motion` (in `shell/pointer/tests/fold_samples.rs` on `aura/one-fold-motion-rus375`, not on main yet) clicks `at.y + 1` to get around it.

## Step 1: Get RUS375's test onto the branch

- Call `git_start_task`, then fetch and merge `origin/main`.
- If `fold_samples.rs` is still not on main, merge `origin/aura/one-fold-motion-rus375` into this branch so its test can be edited. Never push that branch. When it lands first, the later merge of main resolves cleanly.

## Step 2: Reproduce with failing tests first

- Add a desktop pointer test, `shell/pointer/tests/bench_rows.rs`, registered in `tests/mod.rs`. It uses the same stage as `fold_samples.rs`: two benchmarks, one with agents, on the BENCH tab. It moves the pointer to `cell_point` on the first line of each item, past the icon column, and presses. It asserts that the benchmark is shown or highlighted and that the search does not take keys. It also presses the first line's icon column and asserts the fold flips. A last case presses the search row's text and asserts the search takes keys.
- In the same test, while debugging, compare four things: the band (`rows`, `shown`, `heads`, `lead`, `tall`, `single`), `areas.list_search`, `bench.rows_area`, and the cell `cell_in_bands` returns for the first line's centre. This shows which layer is wrong. The extra output is removed before shipping.
- Add a terminal test in `app/apps/bench/tests/two_rows.rs`. It clicks item 0's first line through `handle_mouse` after a real draw, at the default pitch and again after `set_list_pitch(ListPitch { cell: 18, gap: 9 })`. It checks the bench is picked and the search is not focused.

## Step 3: Fix the layer that disagrees

These are the likely causes, in the order to check them. The fix belongs to whichever one the test shows:

- **The band shape.** The BENCH band's lead or heads may not be applied when the pointer reads it. One way: `shape_list_band` finds a different band by `rows.start`. Another: a second band over the same rows answers `holds` first. Then the search row is painted or mapped at the items' two-line pitch, so the item's first line maps to grid row 0. The fix is in `list_items_headed` or `shape_list_band`: one headed band per list, shaped where the pointer reads it.
- **The desktop mapping.** `cell_in_bands` or `RowPitch::row_at` may disagree with where the row is painted. For example, `rise` or `lead` could be counted twice for a band led by a heading over two-line items. The fix is in `pitch.rs`, with a unit test next to `paint/bands/tests/led.rs` for a two-line band led by a single-line head.
- **The terminal hit-test.** `areas.list_search` or `bench.rows_area` may be recorded wrong, or overwritten later in the frame. The fix is in `search_row` or `split_search`, and it would fix the terminal too.

The fix stays in the shared layer, not in a special case for BENCH. WORKFLOWS uses the same `split_search(..., WORKFLOW_ROWS, ...)` path, so the desktop test also clicks a workflow's first line once the cause is known. If it shares the cause, the same fix covers it.

## Step 4: Switch RUS375's test back to the first line

In `a_benchmark_folds_and_opens_with_the_one_motion`, click `Position::new(hit.x + 1, at.y)` and drop the comment about the search row taking the clicks. If the arrow turning on the first line now changes what the fold motion sees, adjust the sample's `skip` or reading area. Keep the assertions as they are.

## Step 5: Check and ship

- From `repos/aura-harness`, run `cargo fmt`, then `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`.
- Run `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop` (or the touched crates' `--test it` targets plus their lib tests).
- Run `bash scripts/check_file_size.sh`.
- Add `repos/aura-harness/changelog.d/bench-first-line-click-goes-to-search-rus380.md`. Then `git_ship`.
- Report the cause found in step 2, the fix, and whether the terminal shared the bug.

## Decisions

- RUS375's branch is merged into this one only if it has not landed on main yet. Its test is changed here, as the assignment asks, rather than on RUS375's branch.
- The terminal gets its own first-line test whatever the cause. If the cause turns out to be desktop-only, the report says the terminal does not share the bug, with that test as evidence.
