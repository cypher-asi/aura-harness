---
name: Fast queue live run view and hanging-indent wrapping
overview: Make the merge's live run view (the panel a QUEUE row opens over the chat) open, follow and scroll in time that does not grow with the log. Do it by fixing the quadratic layout on every frame and the quadratic line split as output arrives, and by keeping wrapped-row counts between frames. Long output lines wrap at word and path boundaries, with continuation rows indented under the start of the line's text.
created_at: 2026-12-04T19:09:00Z
author: fc37c8ae82777394babd54c55b4256e0a3a565a1ad73e04df781e50808af0261
model: claude/claude-opus-5-5
machine: aura-rus388-fc37
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: perf-before
  content: Add the ignored merge_entry_perf test and record the before numbers
  status: pending
- id: data
  content: Make RunOutputView push linear and clean lines once; add generation, restart and RUN_LINES 20k; set restart in watch.rs
  status: pending
- id: wrap
  content: Add row_starts, row_count, hanging_indent and hang_wrap in detail/wrap.rs with table tests
  status: pending
- id: rows-cache
  content: Add OutputRows, an incremental row-count cache, with tests that it doesn't reprocess
  status: pending
- id: virtual
  content: Add Source::Run and draw the entry panel's head plus only the visible output rows; remove the quadratic starts
  status: pending
- id: runner
  content: Switch the runner panel to cleaned lines, output_heading and hanging wrap, capped at 5,000 running lines
  status: pending
- id: follow
  content: Make the entry panel follow output at its bottom, sharing the runner panel's follow logic
  status: pending
- id: render-tests
  content: Add rendered tests for wrap indent, counter, follow and no duplicate on reopen
  status: pending
- id: perf-after
  content: Rerun the perf test and write docs, performance numbers and the changelog fragment
  status: pending
- id: ship
  content: Run fmt, clippy -D warnings, tests and the file-size check, then git_ship
  status: pending
---

# Fast queue live run view and hanging-indent wrapping

Make the merge's live run view (the panel a QUEUE row opens over the chat) open, follow and scroll in time that does not grow with the log. Do it by fixing the quadratic layout on every frame and the quadratic line split as output arrives, and by keeping wrapped-row counts between frames. Long output lines wrap at word and path boundaries, with continuation rows indented under the start of the line's text.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Add the ignored merge_entry_perf test and record the before numbers
- [ ] Make RunOutputView push linear and clean lines once; add generation, restart and RUN_LINES 20k; set restart in watch.rs
- [ ] Add row_starts, row_count, hanging_indent and hang_wrap in detail/wrap.rs with table tests
- [ ] Add OutputRows, an incremental row-count cache, with tests that it doesn't reprocess
- [ ] Add Source::Run and draw the entry panel's head plus only the visible output rows; remove the quadratic starts
- [ ] Switch the runner panel to cleaned lines, output_heading and hanging wrap, capped at 5,000 running lines
- [ ] Make the entry panel follow output at its bottom, sharing the runner panel's follow logic
- [ ] Add rendered tests for wrap indent, counter, follow and no duplicate on reopen
- [ ] Rerun the perf test and write docs, performance numbers and the changelog fragment
- [ ] Run fmt, clippy -D warnings, tests and the file-size check, then git_ship

<!-- end of generated header: edit below -->

## What the panel does today

A click on a QUEUE row opens `DetailView::MergeEntry`, drawn by `renderer/detail/merge_entry.rs`. That panel draws in both front ends, because the desktop paints the same ratatui buffer. While the panel is open, the session's `factory/service/watch.rs` reads the run's log every second and sends only the new bytes as `ChannelCommand::MergeRunnerOutput`. The UI appends them to `RunOutputView` (`aura-ui/src/events/views/merge_runner.rs`, capped at `RUN_LINES` = 5,000). Fetching is already incremental. All the cost is in the UI:

- **Every frame does quadratic work.** `draw_lines` in `merge_entry.rs` builds `starts` as `(0..=total).map(|line| source.rows_before(line, width))`. `rows_before` is itself a loop over every earlier line that measures `Line::width`. With 5,000 lines that is about 12.5 million line measurements per frame. A frame is drawn on each wheel tick, each pointer move that changes hover, each output part (one a second) and the 1-second live timer. This is the main cause of "extremely low performance".
- **Every frame rebuilds the whole document.** `detail_doc`, through `merge_runner::output_lines`, runs `strip_ansi` and the tab replacement on all 5,000 lines. It pushes them through `Info::indented`, which stores them twice (lines and blocks), and `draw_entry` then clones `doc.lines` once more.
- **Taking in output is quadratic in the part's size.** `RunOutputView::push` calls `partial.find('\n')` and then `drain(..=end)` from the front, once per line. The first part a watch sends can be 1 MB (`READ_MAX`), about 10,000 lines, and each drain shifts the rest of the megabyte. That alone costs seconds when the panel opens.
- **Reopening duplicates the log.** A new watch reads the log from the start again. `MergeRunnerLogs::apply` appends to what the UI already holds (it is never cleared), so every reopen adds the log a second time, up to the cap.
- **Wrapping breaks mid-word at column 0.** `Source::Styled` uses `hard_wrap(line, width, "")`. It breaks character by character, and continuation rows get no indent. That is why a lone `k` shows at column 0, and why the path wraps outside the indentation.
- The entry panel never follows new output, unlike the runner panel.

## Step 1: Measure before changing anything

Add an ignored perf test, `crates/ui/aura-ui-terminal/src/renderer/tests/merge_entry_perf.rs`, registered in `renderer/tests/mod.rs`. It must use only APIs that exist on main today, so it runs unchanged before and after. It reuses `queue_app_with_events`, `send_queue` and `open_entry` from `renderer/tests/channel_queue.rs`, plus a `TestBackend` terminal of 200×60, and it opens the runner panel with `open_merge_runner`. For N = 5,000 and 20,000 cargo-test-like lines (some longer than the panel, some with long paths), it reports the best of 3 runs for each of these:

- **Apply:** the first output part of N lines.
- **Open:** the first frame after the entry panel opens.
- **Idle:** a frame with no change.
- **Scroll:** a page scroll plus its frame, averaged over 30.
- **Follow:** appending 20 lines plus a frame, averaged over 30.
- **Expand:** a frame at a new width.
- **Runner panel:** one frame of the runner panel with the same run.

Run it with `cargo test --release -p aura-ui-terminal --lib merge_entry_perf -- --ignored --nocapture` on the fresh branch before any fix. Record the numbers. Note that the "before" 20,000 case holds only 5,000 lines.

## Step 2: Take output in once, linearly

These changes are in `aura-ui/src/events/views/merge_runner.rs`:

- **`push` becomes linear.** Append the text to `partial`, `rfind('\n')`, `split_off` the unfinished tail, and walk the whole part with `split_terminator('\n')`.
- **Each line is cleaned once, on the way in.** Keep only the text after its last `\r` (what a terminal shows for a progress line), then run `crate::ansi::strip_ansi` and turn tabs into four spaces. The view then never strips again; the partial line is cleaned when drawn.
- **A new field, `RunOutputView::generation: u64`, records each reset.** `MergeRunnerLogs` keeps a counter and bumps it whenever a run starts over (a new attempt or a restart). Layout caches key on it.
- **A new field, `RunOutput::restart: bool`, marks a part that starts the run's output over.** `apply` resets the run when it is set. In `watch.rs`, `read` sets it on the first part of each watch (`from.is_none()`). This fixes the duplicated log when the panel reopens.
- **`RUN_LINES` rises from 5,000 to 20,000.** That covers a whole 1 MB first read of typical test output, about 2 to 3 MB per run held. The runner panel keeps showing at most 5,000 lines of a running run (a new `RUNNING_LINES` in `renderer/merge_runner/mod.rs`), so its behaviour and per-frame cost do not change.

Update the struct literals in `renderer/tests/merge_entry_panel.rs`, `renderer/tests/merge_runner.rs` and the module's own tests.

## Step 3: Wrapping with a hanging indent

Extend `renderer/detail/wrap.rs` (keeping `hard_wrap` for code views) with:

- **`row_starts(text, first, rest)`** returns the byte offsets where each continuation row starts, for rows `first` columns wide and then `rest` wide. It breaks after whitespace, after `/` or `\`, and after `::`. It falls back to breaking by character only when a single word is wider than the row. Spaces at a break are dropped from the start of the next row.
- **`row_count(text, first, rest)`** counts the same rows without allocating, so measuring and drawing always agree.
- **`hanging_indent(text, width)`** is the display width of the line's leading whitespace, capped at half the width so every row still makes progress.
- **`hang_wrap(line, width)`** wraps a styled `Line` with these rules, slicing spans at the break offsets and starting each continuation row with the hanging indent.

A run's output line is drawn as the document's two-column indent plus its text. So its continuation rows start at 2 plus its own leading spaces, under the start of its text. `test tree::a_combination_… ... ok` keeps `ok` with its row's words. The `Running unittests src/lib.rs (/home/boxd/…)` path breaks after a `/` and continues under `Running`.

## Step 4: Keep row counts between frames

Add `app/apps/channels/output_rows.rs` with `OutputRows`, held as a new field on the channels state next to `runner_logs`:

- **The key** is the entry id, the run's `generation` and the width. A different key clears the cache.
- **The stored data** is the absolute number of the first measured line (from `RunOutputView::dropped`), plus a `VecDeque` of running row totals and the total before the first line.
- **`sync(key, run, measure)`** first pops lines dropped from the front, which costs nothing to re-measure. It then measures only the lines appended since the last sync, and returns how many it measured.
- **`rows(line)`, `rows_before(line)` and `total()`** answer in O(1).

The unfinished line is never cached; it is measured when drawn.

## Step 5: Draw only what is on screen

Split `channel_queue::detail::detail_doc` so the entry panel's document is the head only: the entry's facts, its links, times and buttons, and the `OUTPUT` heading with its note. The run's lines come straight from the `RunOutputView`. Factor the heading out of `merge_runner::output_lines` as `output_heading`, which the runner panel keeps calling before its lines.

In `renderer/detail/source.rs` (split into `source/mod.rs` and `source/run.rs` if it nears 500 lines), add `Source::Run`. It holds the head lines and an optional body (the run's output, its `OutputRows` and the muted style).

| Method | Head lines | Body lines |
|---|---|---|
| `len` | counted | counted |
| `rows` | `row_count` | the cache |
| `rows_before` | a short sum | the cache |
| `visible` | `hang_wrap` | wrapped and styled only for rows on screen |

`last_page_start`, `fully_shown` and `start_ending_at` then cost O(rows on screen).

Rewrite `merge_entry::draw_entry` around it:

- Read the scroll first. Take `OutputRows` out of the app with `mem::take`, sync it against the run, build the source, draw, then put the cache back before `set_merge_entry_marks`.
- Replace the quadratic `starts` with prefix sums over the head lines only. Links and times only ever sit in the head.
- The counter stays `first+1 - first+shown / total` in source lines (head plus output). A wrapped line still counts as one, so `616-650/5028` keeps meaning lines.

The runner panel (`draw_record` for `DetailView::MergeRunner`) switches to `Source::Run` with no body. Its output lines are built from the cleaned text, so they get the same hanging-indent wrapping. Records, processes, threads and files keep their current wrapping.

## Step 6: Follow a running merge

Add `follow` and `max_scroll` to `EntryPanel`, mirroring `RunnerPanel`. The panel still opens at its top, so the facts show first. Once it is scrolled to its bottom (with End or the wheel), it follows new output. Scrolling up stops following, and the footer then adds `· N more below, End follows`, as the runner panel's does.

To do this, generalise `runner_panel_drawn` and `runner_panel_scrolled` in `runner_panel.rs`, and `detail_follows`, so they cover both panels. `apply_drawn` in `detail/mod.rs` already calls them.

## Decisions

- **Expand and wrapping.** Wrapping always follows the panel's current width. Expand (maximise) or restore re-wraps the whole output once at the new width (one O(N) measure) and then stays incremental. Scroll is kept in source lines, so the reader stays on the same line and only the number of lines that fit changes. Wrapping is never turned off by expanding.
- **Break points** are whitespace, `/`, `\` and `::`. A word wider than the row breaks by character. Continuation rows hang under the start of the line's text, at most half the width in.
- **The counter counts source lines**, not screen rows, in both panels.
- **`RUN_LINES` is 20,000.** The runner panel shows at most 5,000 lines of a running run and 40 of a finished one, as before.
- **A watch's first part replaces what the UI held.** There is no resume-from-offset protocol: re-sending at most 1 MB in-process is cheap once taking it in is linear.
- **Records, processes, threads and code views keep their wrapping.** Changing them is out of scope.
- **Not changed:** `log_tail::Reading::read_more` on the queue side has the same drain-per-line pattern, but it feeds the run log, not this view. It goes in the report as a follow-up.

## Tests

- **Wrapping (table-driven, in `detail/wrap_tests.rs`):** the screenshot's test line keeps `ok` whole, and its continuation sits under the text. A path breaks after `/` with a hanging indent. An over-long word breaks by character. The hanging indent is capped at half the width. Wide characters are measured by width. `row_count` equals the number of rows `hang_wrap` makes for every case.
- **Following without reprocessing (unit tests in `output_rows.rs`):** a counting `measure` sees 1,000 calls on the first sync, then only the 10 new lines after a push of 10. Lines dropped at the cap cost no calls and leave `rows_before` right. A width change or a new `generation` measures again.
- **Data:** parts split mid-line join correctly. A part of 20,000+ lines keeps the newest `RUN_LINES`. ANSI codes, tabs and `\r` are cleaned on the way in. A `restart` part replaces the held output; this test fails on main.
- **Rendered (in `renderer/tests/merge_entry_panel.rs`, or a new `merge_entry_wrap.rs` if that file grows past the limit):**
  - At width 60, a long output line's continuation row starts at its indent column and never at column 0.
  - The footer reads `1-M/total` with the right total, and the same total after a width change.
  - A panel at its bottom stays there as lines arrive. A panel scrolled up stays put and shows `more below`.
  - Reopening the panel does not double the line count.

## Docs, changelog and checks

- In `docs/design-system.md` under Decisions, add the run-output wrapping rule, the break points, the hanging indent, the expand behaviour and the counter.
- In `docs/merge-queue-runner.md` ("Seeing a run live"), describe the `restart` part, the 20,000-line hold, the merge panel following at its bottom and the incremental layout. Add a one-line pointer in `docs/merge-queue-roadmap.md`.
- In `docs/performance.md`, add a "Merge queue live run view" section with the command and the before and after table.
- Add the changelog fragment `repos/aura-harness/changelog.d/fast-queue-live-run-view-and-long-line-w-rus388.md` (or named after the branch `git_start_task` makes), with Fixed (speed, duplicate log on reopen, wrapping) and Changed (following, 20,000 lines).
- Run from `repos/aura-harness`: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui -p aura-ui-terminal -p aura-app`, and `bash scripts/check_file_size.sh`. Rerun the perf test for the after numbers, then `git_ship`. If the queue reports conflicts with RUS387's QUEUE-row work (for example in `channels/mod.rs` or `entry_panel.rs`), merge main and resolve.
