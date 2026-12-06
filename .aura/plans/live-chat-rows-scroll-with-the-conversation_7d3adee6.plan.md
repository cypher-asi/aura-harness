---
name: Live chat rows scroll with the conversation
overview: The desktop app pins the live tail (working line, thinking preview, show all thinking, running command) to the bottom of the chat body, so it paints over history when the user scrolls up. Place the tail right after the conversation's last block instead, paint it only when that block is placed, and lock the behaviour in with desktop and terminal tests.
created_at: 2026-12-05T23:59:22Z
author: f52698c9fb4edde53bcc91eb8752d29e4117b4f3de6f081deead39b55cba9fa3
model: claude/claude-opus-5-5
machine: aura-rus507-f526
todos:
- id: start
  content: Start a fresh branch with git_start_task
  status: pending
- id: desktop-fix
  content: Place the desktop tail after the doc's last block in chat/paint/tail.rs and paint.rs; drop working_top; add tail_band probe
  status: pending
- id: desktop-tests
  content: 'Add shell/pointer/tests/native_tail_scroll.rs: scrolled-up thinking, running command, no overlap, no jump, following'
  status: pending
- id: tui-tests
  content: 'Add renderer/tests/live_tail_scroll.rs: tail moves with content, off screen when scrolled up, lines-below count, following'
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, both crates' tests and check_file_size.sh
  status: pending
- id: ship
  content: Write the changelog.d entry and git_ship
  status: pending
---

# Live chat rows scroll with the conversation

The desktop app pins the live tail (working line, thinking preview, show all thinking, running command) to the bottom of the chat body, so it paints over history when the user scrolls up. Place the tail right after the conversation's last block instead, paint it only when that block is placed, and lock the behaviour in with desktop and terminal tests.

## Todos

- [ ] Start a fresh branch with git_start_task
- [ ] Place the desktop tail after the doc's last block in chat/paint/tail.rs and paint.rs; drop working_top; add tail_band probe
- [ ] Add shell/pointer/tests/native_tail_scroll.rs: scrolled-up thinking, running command, no overlap, no jump, following
- [ ] Add renderer/tests/live_tail_scroll.rs: tail moves with content, off screen when scrolled up, lines-below count, following
- [ ] Run fmt, clippy -D warnings, both crates' tests and check_file_size.sh
- [ ] Write the changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## Where the bug is

The live tail is built once, in `aura-ui-terminal/src/renderer/chat_panel/live_tail.rs`: the working line (`⬢ Thinking… 8s`, `Running …`), the last rows of the running thought and the `show all thinking` row.

**The terminal UI already scrolls it with the content.** `chat_panel/rows.rs` (`layout_rows`) counts the tail's rows into the conversation (`content = tail_start + tail.lines.len()`). `chat_panel/visible.rs` (`push_tail`) only keeps the tail rows that fall in the window, like a block's rows. `App::sync_chat_scroll` holds the view still while scrolled up as rows are added. `↓ N lines below` comes from the scroll offset, so it already counts the tail. The terminal UI needs no code change, only tests that pin this down.

**The desktop app pins it.** It gets the tail as `HostedChat::tail` and paints it in `aura-desktop/src/chat/paint.rs` (`paint_view`):

```rust
let tail_top = working_top(end, (top, bottom), tail, space.gap);
// working_top: end.map_or(top + gap, |end| end + gap).min(bottom - tail)
```

`end` is the bottom of the last block *placed*, not the last block of the conversation. When the user scrolls up, `scroll::place` (`from_anchor`) stops at the first block that reaches the body's bottom, so `end` is below the screen and `.min(bottom - tail)` clamps the tail to the bottom of the body, painting it over whatever history is there. That is the screenshot: the preview and `show all thinking` drawn over the scrolled-up text. Following the end, the runway (`runway_of`) already leaves room for the tail, so the clamp never mattered there.

## The desktop fix

The tail is the conversation's last element, so it goes a gap under the conversation's **last block**, and nowhere else:

- In `chat/paint/tail.rs`, add a function that works out where the tail starts. If the doc has no blocks, it starts a gap under the top, as today. If the last placed block is the doc's last block, it starts at that block's end (`draw_placed`'s `end`) plus the gap. Otherwise it returns `None`: the last block is below the screen, so the tail is too. Nothing is clamped to the bottom.
- `tail::paint` takes that `Option<f32>` and the body's bottom. It paints the tail only when the tail starts above the bottom. Rows that run past the bottom are cut by the existing clip (`self.cut`), as a block's rows are. It returns a small `TailPainted` struct: the band the tail took (top and bottom) and the existing `ThoughtSpot`. When nothing is painted, it returns the default, so a click can't hit a toggle row that is off screen.
- In `paint.rs`, swap the `thought: tail::ThoughtSpot` field for `tail: tail::TailPainted`. Update `forget_view` and `hit` (`self.tail.thought.hit(at)`), and delete `working_top`. `runway_of` is unchanged, so following still leaves room for the tail and keeps it in view as it grows. `paint.rs` stays under 500 lines, since `working_top` goes and the new logic lives in `tail.rs`.
- In `chat/paint/probe.rs` (test only), add `tail_band() -> Option<(f32, f32)>` next to `thought_point()`.

Scrolled up, the desktop places blocks from the grid's anchor block, and the grid holds its first row still as the tail grows. So the view does not jump while thinking streams, and the `N lines below` label (drawn by the grid) includes the tail rows.

## Tests that fail on the old behaviour

**Desktop.** Add a new module `aura-desktop/src/shell/pointer/tests/native_tail_scroll.rs` and register it in `tests/mod.rs`. It reuses `native_follow::{with_notes, view, last_of, ON}`. A turn runs with `TurnStarted`, `StartThinking` and `AppendThinking` of several lines. A second case runs a command with `ShowTool` (`run_command`, `shell_script`).

- **Scrolled up, thinking:** scroll up 60 rows so the last block is off screen. Assert the view is not following, `tail_band()` is `None` (or starts at or below the body's bottom) and `thought_point()` is `None`. Old code paints the band at `bottom - tail`, so this fails.
- **Scrolled up, running command:** the same check with the `Running …` working line.
- **No overlap anywhere:** scroll up row by row from the end. At each step where the tail is painted, its top equals the last doc block's bottom plus a gap (within `ON`), and no shown block's bottom is below the tail's top. Old code clamps the tail over the last block once that block reaches the bottom, so this fails.
- **Scrolled up, growing:** note the top of a shown block. Append more thinking and let the timer tick (draw again), then assert that top has not moved and the tail is still not painted.
- **Following:** at the end, with thinking streaming, the band lies inside the body, right under the last block. After each of several `AppendThinking` calls, while the preview grows to its six rows, `view.following` stays true and the band stays inside the body.

**Terminal UI.** Add `aura-ui-terminal/src/renderer/tests/live_tail_scroll.rs` and register it in `renderer/tests/mod.rs`. It builds on `chat_edge_gaps::notes()` (40 notes), `submit_message`, `render_rows_sized` and `line_with`.

- **Scrolled up, thinking and a running command:** scroll up 1 row at a time from the end. While the working line shows, its screen row goes down by exactly one per step, so it moves with the content rather than staying put. Once it has left the screen, no row shows the working line, the preview or `show all thinking`, history rows show whole, and `↓ N lines below` reads at least the tail's row count.
- **Following:** with a growing thought (`AppendThinking` several times), the working line and the toggle row stay on screen above the chat's bottom line, and no `lines below` label shows.

`renderer/tests/chat_floor.rs` and the desktop `small_window.rs` are not touched, and they must still pass.

## Checks and shipping

Run these from `repos/aura-harness`:

- `cargo fmt`
- `cargo clippy -p aura-desktop -p aura-ui-terminal --all-targets -- -D warnings`
- `cargo test -p aura-desktop native_tail_scroll native_thought native_follow small_window`
- `cargo test -p aura-ui-terminal live_tail_scroll chat_floor thinking_preview`
- Then both crates' full test suites.
- `bash scripts/check_file_size.sh`

Add a changelog entry in `repos/aura-harness/changelog.d/<branch>.md` and ship through `git_ship`.

## Decisions

- The terminal UI's layout is left as it is, since it already treats the tail as content. Its new tests guard that, so a later zui migration (RUS506's batches) can't pin the tail again unnoticed.
- When the conversation's last block is not on screen, the tail is not painted at all, rather than painted below the clip. That keeps its thought toggle from being hit off screen.
