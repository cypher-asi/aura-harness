---
name: Fix main's desktop tests, clippy and file size
overview: Make repos/aura-harness on main pass fmt, clippy with warnings denied, the whole test suite and the file-size check again. Fix the cause of each failure rather than allowing lints, then ship through the merge queue.
created_at: 2026-12-02T05:43:22Z
author: c1622cf9c2f963ae037499d92312f6017bfcd29735f17613bd6131aa99fd8a76
model: claude/claude-opus-5-5
machine: aura-rus223-c162
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: terminal-lints
  content: Remove name_style and PAD_TOP/pad_top/padded in aura-ui-terminal, updating callers and tests
  status: pending
- id: terminal-test
  content: Shorten the channel_member_chat test with a click helper
  status: pending
- id: desktop-lints
  content: Fix turn.rs map_or and pitch.rs is_horizontal_box as a const string
  status: pending
- id: band-helper
  content: Add the cfg(test) band_row_span helper in paint/bands.rs and re-export it
  status: pending
- id: split-lists
  content: Split pointer/tests/lists.rs into lists/{mod,tall_rows,chat_stack}.rs, fixing low_on and shortening the chat fold test
  status: pending
- id: menus-test
  content: Shorten the menus.rs copy-log test with helpers
  status: pending
- id: verify
  content: Run fmt, clippy -D warnings, workspace tests and the file-size check
  status: pending
- id: ship
  content: Write the changelog entry, merge main and git_ship
  status: pending
---

# Fix main's desktop tests, clippy and file size

Make repos/aura-harness on main pass fmt, clippy with warnings denied, the whole test suite and the file-size check again. Fix the cause of each failure rather than allowing lints, then ship through the merge queue.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Remove name_style and PAD_TOP/pad_top/padded in aura-ui-terminal, updating callers and tests
- [ ] Shorten the channel_member_chat test with a click helper
- [ ] Fix turn.rs map_or and pitch.rs is_horizontal_box as a const string
- [ ] Add the cfg(test) band_row_span helper in paint/bands.rs and re-export it
- [ ] Split pointer/tests/lists.rs into lists/{mod,tall_rows,chat_stack}.rs, fixing low_on and shortening the chat fold test
- [ ] Shorten the menus.rs copy-log test with helpers
- [ ] Run fmt, clippy -D warnings, workspace tests and the file-size check
- [ ] Write the changelog entry, merge main and git_ship

<!-- end of generated header: edit below -->

## What is broken on main today

I ran every gate on main at `be98dbcb4`. `cargo fmt --check` is clean. `cargo test --workspace --no-fail-fast` fails only the two aura-desktop tests in `shell/pointer/tests/lists.rs`. The file-size check flags only `lists.rs`, at 525 lines. A plain `cargo clippy --workspace --all-targets` (without `-D warnings`, so it gets past aura-ui-terminal) finds three more problems than RUS218 listed:

- In `aura-ui-terminal`, `name_style` is dead code in `renderer/side_list.rs`, and there is an absurd comparison in `renderer/chrome.rs:35`.
- In the `aura-ui-terminal` tests, a 56-line test sits in `renderer/tests/channel_member_chat.rs`.
- In `aura-desktop`, `turn.rs:197` uses `map().unwrap_or()`, and `is_horizontal_box` in `paint/bands/pitch.rs:138` is 52 lines. RUS218 did not list this one.
- In the `aura-desktop` tests, `folding_the_chat_lists_turns_their_chevrons_and_moves_the_rows` in `pointer/tests/lists.rs:331` is 141 lines, and `copy_log_and_c_put_the_log_on_the_clipboard_and_say_so` in `pointer/tests/menus.rs:37` is 51 lines. RUS218 did not list either.

Cargo also prints "unused dependency `workspace-hack`" for three manifests. That is cargo's own manifest lint, it does not fail `-D warnings`, and hakari manages those lines, so I will leave them alone.

None of these files overlap q698 (`grid.rs`, `paint/tests/mod.rs`, `snapshot/gaps.rs`, terminal `lib.rs` and `renderer/mod.rs`). They also overlap no other open `aura/*` branch.

## Why the two desktop tests fail: the tests are wrong, not the code

Commit `92627de20` ("Run panel bodies from the top border to the bottom one") set `PAD_TOP` to 0. Since then a list band starts on the first row under the panel's top border. The same commit added `paint/bands/pitch.rs`, where `RowPitch` makes such a band reach half a cell up into the border stroke (`rise`) and spreads the band's pixel span over its lines (`line` can be more than `tall`). The commit also routed the pointer through `cell_in_bands`, which maps a pixel back through the same `RowPitch`. Painting and hit-testing share one model, so a click lands on the row that is painted under it.

The two tests still place their "low on row k" point with the old model: `top + k * tall + 0.9 * tall`, with no rise and no stretch. That point is about 9 px (half a cell) lower than the painted row, so it falls in row k+1. That explains both failures exactly:

- The click test aims at row 4 and opens the agent on row 5 (`a00` instead of `a01`).
- The drag test presses on row 0 and gets `b`. It drops on row 3 and gets `d`. The result is `a c d b` instead of `b c a d`.

**Fix:** the tests ask the painter where a row is painted, instead of rebuilding a stale copy of the geometry. I will add a test-only helper next to `cell_in_bands` in `paint/bands.rs` and re-export it from `paint/mod.rs` under `#[cfg(test)]`:

```rust
/// Where `band`'s row `k` is painted, in pixels below the top of the
/// grid's first row: its top and its bottom. The inverse of
/// [`cell_in_bands`], for tests that point at a row.
#[cfg(test)]
pub(crate) fn band_row_span(band: &ListBand, metrics: Metrics, cells: &[Cell], cols: usize, k: u16) -> (f32, f32) {
    let pitch = pitch::RowPitch::of(metrics, band, cells, cols);
    let grid_top = f32::from(band.rows.start) * pitch.grid;
    (grid_top + pitch.top(k), grid_top + pitch.top(k + 1))
}
```

`low_on` in the tests becomes `origin.y + bar + top + 0.9 * (bottom - top)`, using `stage.shell.cells` and `cols`. The click test uses `low_on` instead of its inline copy, and keeps its "the plain grid would put it elsewhere" assertion so it still proves the band mapping is exercised.

## Clippy fixes, by cause

- **`name_style`.** Commit `8fddd61e8` moved the to-do drawer's item drawing off `name_style`. Since then only tests call it, and it ignores its `Tone`. I will delete it and point the `Tone` docs at `components::content_text`. The two tests that compared against it (`side_list::tests::every_name_is_content_gray` and `todo_drawer/rows/tests.rs`) will compare against `content_text(&theme)` instead.
- **Absurd comparison in `chrome.rs`.** `PAD_TOP` is 0, so `pad_top` is the identity function and `inner.height <= PAD_TOP` is the flagged comparison. I will remove `PAD_TOP`, `pad_top` and `padded`, which equals `pad_sides` now. Their callers will use `inner` or `pad_sides(inner)` directly: `benchmarks/mod.rs`, `flow/mod.rs`, `graph.rs`, `run_log/mod.rs`, `workflow_canvas.rs`, `detail/mod.rs`, `render_body_block` and the chrome unit test. The module docs will be updated to match. No layout changes, because every removed call returned its input unchanged.
- **`turn.rs:197`.** `.map(|cell| cell.symbol()).unwrap_or("")` becomes `.map_or("", Cell::symbol)`.
- **`pitch.rs` `is_horizontal_box`.** The 50-line `matches!` becomes a `HORIZONTAL_BOX: &str` constant holding the same characters, with `HORIZONTAL_BOX.contains(c)`. I will copy the characters exactly from the current arms.
- **Test `channel_member_chat.rs`.** I will lift the `mouse` closure into a module-level `click(app, column, row)` helper for the three left clicks, and add a `hover` helper if needed. That brings the test well under 50 lines without changing what it asserts.
- **Test `menus.rs`.** I will extract the `LogView` command into a `log_view(json)` helper and the button's centre point into a small helper.

## Splitting lists.rs under 500 lines

`shell/pointer/tests/lists.rs` becomes a module directory, registered as before from `tests/mod.rs`:

- `lists/mod.rs` holds the agents-list tests (wheel, fold chevron, fold closes the list) and the shared helpers `row_of`, `click_glyph`, `marks`, `row_span` and `on_row`.
- `lists/tall_rows.rs` holds `agent_on`, `twelve_agents`, `low_on` and the two fixed tests.
- `lists/chat_stack.rs` holds the chat-stack fold test, split into two tests. One test, a dot opens nothing, clicks the to-do dot and the plan dot. The other, folding the chat lists, uses a helper `assert_header_turns(stage, needle, glyph, (start, mid, end))` for the Finished to-dos, queue and to-do headers, so each function stays under 50 lines.

## Checking it

From `repos/aura-harness`, I will run:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-desktop --lib` and `cargo test -p aura-ui-terminal`
- `cargo test --workspace --no-fail-fast`
- `bash scripts/check_file_size.sh`

The changelog entry goes in `repos/aura-harness/changelog.d/<branch>.md`. Then I will merge main and `git_ship`.
