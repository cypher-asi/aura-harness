---
name: BENCH list as two-line rows
overview: 'Every row of the BENCH list becomes a two-line item drawn like a channel''s MEMBERS: a name row with the shared StatusDot and a right-aligned id, then a muted detail row that says what was compared, the result and when it ran (relative_time). Scroll, hover, click, keys and the wheel treat each two-line row as one item. Shipped from aura/bench-two-line-rows-rus206.'
todos:
- id: coord
  content: Tell FEN6 which files change (bench only, status_guides moved); read wheel_every_list BENCH case
  status: pending
- id: detail
  content: 'detail.rs: status dot mapping, benchmark/agent detail text with relative_time, unit tests'
  status: pending
- id: render
  content: 'Renderer: two-line items via tree_row + detail_row, #N/run id right end, BENCH_ROWS scroll view'
  status: pending
- id: app
  content: 'App: BENCH_ROWS in sync scroll and bench_row_at; click, hover, fold, wheel tests'
  status: pending
- id: render-tests
  content: 'Renderer tests: two lines like MEMBERS, dots per state, … cuts, no bold'
  status: pending
- id: ship
  content: STYLEGUIDE, changelog, fmt/clippy/size/tests, PR into the queue, report to COO2
  status: pending
---

# BENCH list as two-line rows

Every row of the BENCH list becomes a two-line item drawn like a channel's MEMBERS: a name row with the shared StatusDot and a right-aligned id, then a muted detail row that says what was compared, the result and when it ran (relative_time). Scroll, hover, click, keys and the wheel treat each two-line row as one item. Shipped from aura/bench-two-line-rows-rus206.

## Todos

- [ ] Tell FEN6 which files change (bench only, status_guides moved); read wheel_every_list BENCH case
- [ ] detail.rs: status dot mapping, benchmark/agent detail text with relative_time, unit tests
- [ ] Renderer: two-line items via tree_row + detail_row, #N/run id right end, BENCH_ROWS scroll view
- [ ] App: BENCH_ROWS in sync scroll and bench_row_at; click, hover, fold, wheel tests
- [ ] Renderer tests: two lines like MEMBERS, dots per state, … cuts, no bold
- [ ] STYLEGUIDE, changelog, fmt/clippy/size/tests, PR into the queue, report to COO2

<!-- end of generated header: edit below -->

## Today

BENCH lives in `renderer/agents/bench/mod.rs`, with labels in `label.rs` and app state in `app/apps/bench/list/mod.rs`. Every row is one line:
- **A benchmark row:** the spinner or a fold arrow, `#3 fix the parser` with its arms muted (`gate vs opus-5-5`), then `format_ago` (`2m`) at the right.
- **Unfolded agent rows** (arm, run, spawned agent): `tree_row` lines under the benchmark.
- **"+ New bench":** pinned to the bottom.

`split_pinned` sends the rows area through `App::list_rows`. `sync_bench_list_scroll` places the list with `WheelViews` in rows, and `bench_row_at` maps a screen row to an index directly.

## The new rows

Every row of the list takes `BENCH_ROWS = 2` lines, benchmarks and the agents under them alike, as MEMBERS gives its subagents two rows too. "+ New bench" stays one pinned line. Using one height for every item keeps scrolling and hit-testing simple: an item is `offset / 2`, exactly as `channel_member_row_at` does it.

```text
▾  ● fix the parser ×20                 #3
     gate vs opus-5-5 · A 3–1 B · 2 h ago
   ├── arm A                       opus-5-5
   │     2 runs
   │   ├── run a-1                      a-1
   │   │     ✓ check · $0.41 · 3 h ago
```

- **Line 1, a benchmark:** the icon column keeps the fold arrow (`▸`/`▾`) of a benchmark with agents, or nothing. The shared `StatusDot` then leads the name.
  - The status: running with no run started yet is `Waiting` (queued), running is `Busy`, done or applied is `Ok` when no run errored and no check failed, else `Failed`, and stopped or dismissed is `Off`.
  - The name is the work (`label::work`, made `pub(super)`).
  - The right end, muted, is the number `#3`: short, and the benchmark's id. This goes through `tree_row`/`AgentRowEnd::definition` as MEMBERS draws its code.
  - The spinner is gone from benchmark rows. The dot carries the state, so a running benchmark no longer redraws at spinner speed; a running agent row keeps its spinner.
- **Line 2, a benchmark**, through the shared `detail_row`, muted and cut with `…`:
  - the arms (`gate vs opus-5-5`);
  - the result: the judge's verdicts as `A 3–1 B`, else the checks as `checks 7/10`, else the runs ended as `4/10 runs`;
  - when it started, as `relative_time` of `started_ms`.
  - Parts that are missing are left out, joined with ` · `.
- **Agent rows:** line 1 is the existing tree row with the guides, spinner and name, and its right end shows the run id (`a-1`) or the arm's model. Line 2 runs the guides on, as `channel_side` does with `status_guides` (moved to a shared `pub(super)` helper so both use it). It holds:
  - for an arm, its model and its run count;
  - for a run, its check (`✓ check`/`✗ check`) or `error`, its cost and `relative_time` of when it was last active;
  - for a spawned agent, its title and when it was last active.

A new module `renderer/agents/bench/detail.rs` holds the status mapping and the detail text as pure functions of the view and "now", so tests need no clock. This keeps `mod.rs` under 500 lines.

## Scroll, clicks, keys and the wheel

All of this goes in `app/apps/bench/list/mod.rs`, with `pub(crate) const BENCH_ROWS: usize = 2`.
- **Rendering:** the renderer passes `(visible_rows / BENCH_ROWS).max(1)` items to `sync_bench_list_scroll`. It draws items `first..` flat-mapped to two lines, and the `ScrollView` counts rows (`total * 2`, `first * 2`).
- **Hit testing:** `bench_row_at` divides the row offset by `BENCH_ROWS`, so hover, clicks and the fold-arrow test land on the item from either of its lines. `on_bench_fold` stays column-based, and only counts on the first line.
- **Keys:** they move by item, which is unchanged. The wheel keeps `wheel_list(WheelList::Bench, ..)` in items, so a notch scrolls three items, as MEMBERS does.
- **Desktop spacing:** BENCH stays a band, through `split_pinned`, so it keeps the desktop's list row height as asked. Each of an item's two lines is 1.3 rows tall there. This is the one difference from MEMBERS, which is drawn on grid rows, and it is noted in STYLEGUIDE.md.
- **Coordination:** before editing, I message FEN6 that only the BENCH files change (`renderer/agents/bench/*`, `app/apps/bench/list/*`) and that `split_pinned`, `wheel_views.rs` and the shared list rows are untouched, except that `status_guides` moves from `channel_side.rs` into a shared spot. I'll check `wheel_every_list.rs`'s BENCH case: it passes items, so it should hold.

## Tests

- **Renderer** (`renderer/agents/bench/tests.rs`, split if it nears 500):
  - a benchmark row renders as two lines, laid out like MEMBERS: the name and the detail start in the same column, and `#N` is right-aligned;
  - each status gets its dot glyph and color, across five states;
  - a long name and a long detail end in `…` within the width;
  - nothing is bold, and the detail is `muted`.
- **Detail text, unit tests:** the result forms (`A 3–1 B`, `checks 7/10`, `4/10 runs`) and the relative time, with a fixed "now".
- **App** (`app/apps/bench/list/tests.rs`):
  - a click on either line of an item selects that item;
  - hover hits it from both lines;
  - a click on the fold arrow on line 1 still folds;
  - with a long list, the wheel scrolls without changing `selected_bench`, and Down moves one item.
- The existing bench tests that assume one row per item are updated to the new layout.

## Ship

- Update STYLEGUIDE.md: the BENCH section and the line in Panel Bodies that lists two-row items. Add `changelog.d/bench-two-line-rows-rus206.md`.
- Run fmt, clippy on the touched files, the file-size check, and tests for aura-ui-terminal, aura-ui-widgets and aura-desktop.
- Merge main, push, and open a PR. This machine only pushes `aura/channels-ui-polish-batch-rus206`, so the branch content goes there, as with #141. The PR goes into the queue, or I merge it with `gh pr merge --merge --match-head-commit` if no queue picks it up. COO2 said not to merge by hand, so I'll leave it to the queue if it's active.
