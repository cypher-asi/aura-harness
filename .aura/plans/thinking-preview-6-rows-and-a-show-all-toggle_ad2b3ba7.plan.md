---
name: 'Thinking preview: 6 rows and a show-all toggle'
overview: Make the live thinking preview under the `⬢ Thinking…` line twice as tall (6 rows), and add a `▸ show all thinking` / `▾ hide thinking` row. It opens the turn's thoughts right in the conversation and folds them back, in the terminal UI and in the desktop app's chats (coordinator and agents).
created_at: 2026-12-05T20:21:34Z
author: 757640b6e5ef0fdc872c8b0d502cc288a8f91f1243735441430868de572f01d8
model: claude/claude-opus-5-5
machine: aura-rus476-7576
todos:
- id: start
  content: Start the task branch with git_start_task
  status: pending
- id: cache
  content: Add ChatLineCache::live_group_of / steps_in in chat_lines/live_groups.rs
  status: pending
- id: app
  content: Add app/running_thought.rs (RunningThought, toggle, start-open rule), wire stream.rs, ToggleTarget::Thought, chat_hits
  status: pending
- id: tail
  content: 6-row preview plus show/hide toggle row in live_tail.rs; record and light tail toggles in rows.rs/visible.rs
  status: pending
- id: hosted
  content: HostedChat.thought + ChatAction::ToggleThought in view/chat and host_chat.rs
  status: pending
- id: desktop
  content: 'Desktop: tail toggle hit in chat/paint/tail.rs, ChatHit::Thought, fold motion in pointer/chat.rs'
  status: pending
- id: tests
  content: Update thinking_preview tests, add thinking_fold.rs and desktop native_thought.rs tests
  status: pending
- id: docs
  content: COLLAPSIBLES.md, STYLEGUIDE.md, changelog.d entry
  status: pending
- id: gates
  content: fmt, clippy, tests for both crates, check_file_size.sh; git_ship
  status: pending
---

# Thinking preview: 6 rows and a show-all toggle

Make the live thinking preview under the `⬢ Thinking…` line twice as tall (6 rows), and add a `▸ show all thinking` / `▾ hide thinking` row. It opens the turn's thoughts right in the conversation and folds them back, in the terminal UI and in the desktop app's chats (coordinator and agents).

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Add ChatLineCache::live_group_of / steps_in in chat_lines/live_groups.rs
- [ ] Add app/running_thought.rs (RunningThought, toggle, start-open rule), wire stream.rs, ToggleTarget::Thought, chat_hits
- [ ] 6-row preview plus show/hide toggle row in live_tail.rs; record and light tail toggles in rows.rs/visible.rs
- [ ] HostedChat.thought + ChatAction::ToggleThought in view/chat and host_chat.rs
- [ ] Desktop: tail toggle hit in chat/paint/tail.rs, ChatHit::Thought, fold motion in pointer/chat.rs
- [ ] Update thinking_preview tests, add thinking_fold.rs and desktop native_thought.rs tests
- [ ] COLLAPSIBLES.md, STYLEGUIDE.md, changelog.d entry
- [ ] fmt, clippy, tests for both crates, check_file_size.sh; git_ship

<!-- end of generated header: edit below -->

## How it works today

The preview is built in `crates/ui/aura-ui-terminal/src/renderer/chat_panel/live_tail.rs`. `live_tail` takes the working line, then `PREVIEW_ROWS` (3) wrapped rows from the end of `App::running_thinking()`. That function, in `app/status.rs`, returns the running thought's text unless its step is opened. The terminal grid puts these `LiveTail` rows at the end of the chat's scrolling rows. The desktop gets the same rows as `HostedChat::tail` and paints them as plain mono rows in `aura-desktop/src/chat/paint.rs`. There they are pinned under the last block and nothing can be clicked.

The whole thought is already kept. `cmd_append_thinking` pushes every delta into the step's `ThinkingStep::text`, and an opened thinking step draws all of it (`renderer/activity/mod.rs::thinking_lines`). So no retention change and no new cap are needed. Only the preview takes a tail, and it already limits wrapping to `PREVIEW_CHARS` per line.

## Design decision: expand in place, not inside the tail

The expanded view cannot live inside the tail. On the desktop the tail is pinned under the last block and kept out of the block scroll. A tail hundreds of rows tall would be cut off at the top and could not be scrolled. Instead, **expanding opens the thoughts in the conversation itself**: the running thinking step, and every other thinking step in the same run of steps, is set expanded, and the group they share is opened. The thoughts then show as blocks just above the working line. They scroll like any other block, keep streaming (a running step is redrawn every frame), and get the desktop's fold motion. This builds on the codebase's existing rule that an opened thinking step shows the whole thought and the preview steps aside.

The affordance is one chevron row, the last row of the tail. It uses the chat's own lowercase style (`… 50 more lines`, `→ records for this turn`) and the fold chevron from `IconView::chevron`:

```text
⬢ Thinking… 4m 16s              ⬢ Thinking… 4m 16s
  …6 rows of the thought…         ▾ hide thinking
  ▸ show all thinking
```

- Collapsed: the working line, up to 6 muted preview rows, then `▸ show all thinking`. The toggle row shows only once the thought has text.
- Expanded: the working line, then `▾ hide thinking`. Clicking it folds the thoughts and returns the group to its default fold, which is folded unless `Ctrl+O` expand-all is on. The preview comes back.
- The working line itself still opens the turn's records, as today.
- While the thoughts are open, the next thought that starts in the same run of steps (after a tool call) starts open too. Expanded mode then lasts through the turn instead of snapping back after every tool call.
- The preview is now shown whenever the running thought is not visibly open. That means its step is folded, **or its group is folded**. This fixes a gap where a thought opened inside a folded running group showed neither the thought nor a preview.

## Terminal UI changes (`aura-ui-terminal`)

- In `renderer/chat_lines/`, a new small `live_groups.rs` (`impl ChatLineCache`) adds `live_group_of(id) -> Option<u64>`. It returns the key of the cached live group of several steps whose kept `steps` hold message `id`. It also adds `steps_in(key) -> Vec<u64>`. `mod.rs` gains only the `mod` line, since that file is at 479 lines.
- A new `app/running_thought.rs` adds a `RunningThought { id, block, text, open }` and three methods. `App::running_thought()` finds the running thinking step and its block: its live group's key, else its own id. It reports `open` = step expanded and the group showing its steps (`group_open` entry, else `activity_expanded`). `App::toggle_running_thought(block) -> bool` sets the run's thinking steps expanded or folded, and inserts or removes `group_open[block]`. It returns false for a stale block. A helper `previous_thought_open()` serves the start-open rule. `running_thinking()` in `status.rs` is removed; `live_tail` was its only user.
- In `app/commands/stream.rs`, `StartThinking` and the implicit start in `cmd_append_thinking` go through one `add_thought()`. It starts the step expanded when `activity_expanded` is on or `previous_thought_open()` is true.
- `app/hit_targets.rs` gets a new `ToggleTarget::Thought(u64)`. `app/chat_hits.rs` routes it to `toggle_running_thought`.
- In `renderer/chat_panel/live_tail.rs`, `PREVIEW_ROWS` goes to 6. `LiveTail` gains `thought_row: Option<(usize, u64)>`, the toggle row and its block. The toggle row is built with a faint chevron and a muted label, and `app.host_icons()` picks the front end's glyphs.
- `renderer/chat_panel/rows.rs` and `visible.rs` record both tail toggles, the turn records row and the thought row, as `ToggleRow`s. Each lights on hover the same way the working line does.
- `renderer/chat_panel/mod.rs` hands the thought row over with the tail.
- In `view/chat/mod.rs`, `HostedChat` gains `thought: Option<ThoughtRow { row, block }>` and `ChatAction` gains `ToggleThought { block }`. `app/host_chat.rs` fills the field and handles the action.

## Desktop changes (`aura-desktop`)

- A new `chat/paint/tail.rs` records the toggle row's pixel rect after the tail is painted. It uses the text column's left and right edges, `tail_top + row * cell_h`, and one cell tall. `ChatPainter::hit` checks it, inside the open area, before the blocks. `paint.rs` changes by about 5 lines: a field, one call in `paint_view`, a clear in `forget_view` and a check in `hit`. This keeps clear of the bottom-gap work another member is doing in the same file.
- `chat/hits.rs` gets a new `ChatHit::Thought { block }`, which maps to `ChatAction::ToggleThought { block }`. It lights, and the cursor becomes a hand.
- `shell/pointer/chat.rs` adds `ToggleThought { block }` to the actions that start the native fold motion on `block`.
- `chat/paint/probe.rs` (test-only) gets `thought_point()` for tests.
- `chat/scroll/tests.rs` needs `thought: None` in its `HostedChat` literal.

## Tests

- `live_tail.rs` unit tests: the preview is the last 6 rows without blank lines, and a long line shows its last 6 wrapped rows.
- `renderer/tests/thinking_preview.rs`, updated for 6 rows: the oldest lines drop out past 6, a long line fills rows +1 to +6, and the front end's tail is the working line, 6 rows and the toggle row, with `HostedChat::thought` pointing at that row.
- A new `renderer/tests/thinking_fold.rs`, with a `mod` line in `renderer/tests/mod.rs`, covers:
  - A click on `show all thinking` shows a 20-line thought whole in the chat, once, with `hide thinking` in the tail.
  - New text keeps streaming in while expanded.
  - A click on `hide thinking` brings back the 6-row preview.
  - Inside a folded running group, expanding opens the group and the turn's earlier thought, and hiding folds the group back to its summary.
  - The next thought after a tool starts open.
  - `ChatAction::ToggleThought` with a stale block does nothing.
- A new desktop test in `shell/pointer/tests/native_thought.rs`: a running thought in the native chat, a click on the toggle row (`ChatHit::Thought`) shows the thought's text in the doc and turns the row into `hide thinking`, and a second click folds it back.

## Docs and gates

- Add a thinking-preview row to `crates/ui/aura-ui-terminal/COLLAPSIBLES.md`'s index and a bullet under "The Chat Column" in `STYLEGUIDE.md`.
- Add `repos/aura-harness/changelog.d/thinking-preview-2x-bigger-expandable-rus476.md`.
- Run from `repos/aura-harness`: `cargo fmt --all -- --check`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal` and `cargo test -p aura-desktop`, and `bash scripts/check_file_size.sh`. Then ship with `git_ship`.

## What could go wrong

- `live_group_of` reads the line cache as of the last frame. For the single frame after a new thought joins a group, the thought counts as a lone step. That costs at most one frame of the old preview state, never a wrong toggle that lasts.
- Hiding the thoughts resets the running group to its default fold, even if the user had opened the group by hand before. This is recorded as the chosen behavior.
