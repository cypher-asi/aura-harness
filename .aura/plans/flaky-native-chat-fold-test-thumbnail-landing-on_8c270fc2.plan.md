---
name: 'Flaky native-chat fold test: thumbnail landing on the click frame'
overview: 'The fold test is flaky because of a real bug: a thumbnail that finishes decoding on the frame a fold starts clears the painted blocks before the fold can take the block''s old painting, so the fold never starts. Fix the order in ChatPainter::paint and add a regression test that lands the thumbnail on the click frame on purpose.'
created_at: 2026-12-03T07:53:48Z
author: 1308f64b313a53ab83d2d925548e2b061802b1e9f36a51cae979ee45687e4578
model: claude/claude-opus-5-5
machine: aura-rus285-1308
todos:
- id: branch
  content: git_start_task for the flaky fold test
  status: pending
- id: thumbs
  content: 'Add ready buffer and #[cfg(test)] wait_decoded to Thumbs; forwarder on ChatPainter'
  status: pending
- id: test
  content: Add regression test landing a thumbnail on the click frame; confirm it fails before the fix
  status: pending
- id: fix
  content: Move start_fold before the thumbnail clear in ChatPainter::paint
  status: pending
- id: stress
  content: Loop native_chat tests and full aura-desktop suite under load
  status: pending
- id: checks
  content: fmt, clippy -D warnings, file-size check
  status: pending
- id: ship
  content: Changelog fragment and git_ship
  status: pending
---

# Flaky native-chat fold test: thumbnail landing on the click frame

The fold test is flaky because of a real bug: a thumbnail that finishes decoding on the frame a fold starts clears the painted blocks before the fold can take the block's old painting, so the fold never starts. Fix the order in ChatPainter::paint and add a regression test that lands the thumbnail on the click frame on purpose.

## Todos

- [ ] git_start_task for the flaky fold test
- [ ] Add ready buffer and #[cfg(test)] wait_decoded to Thumbs; forwarder on ChatPainter
- [ ] Add regression test landing a thumbnail on the click frame; confirm it fails before the fix
- [ ] Move start_fold before the thumbnail clear in ChatPainter::paint
- [ ] Loop native_chat tests and full aura-desktop suite under load
- [ ] fmt, clippy -D warnings, file-size check
- [ ] Changelog fragment and git_ship

<!-- end of generated header: edit below -->

## The cause

`native()` in `shell/pointer/tests/native_chat.rs` sends a message with an image. The first frame asks the thumbnail worker thread (`chat/thumbs.rs`) to decode it, and some later frame takes the answer in `ChatPainter::paint` (`chat/paint.rs`):

```rust
self.rebase(...);
if self.thumbs.take_ready() {
    // Blocks painted with a placeholder get their thumbnail.
    self.blocks.clear();
}
self.start_fold(canvas);
```

`start_fold` only starts a fold when the block's painting from before the click is still in `self.blocks`; it moves that painting into the fold. When the thumbnail answer is taken on the same frame as the click, `self.blocks` has just been cleared, so `start_fold` finds nothing. The request is used up, the group snaps to its new height, and `shell.dirty` stays false. The test then fails at `assert!(stage.shell.dirty, "frames keep coming while it folds")` or at the first top check.

When the test runs alone, a 64x48 PNG decodes in microseconds and is taken by the second draw in `native()`, long before the click. Under a full-suite load the worker thread gets no CPU for a while, and the answer can land on the click frame. That explains one failure under load and three passes alone. The same race exists in the app: a group clicked just as an image finishes decoding opens with no animation. So this is a bug in the fold, not in the test, and `under_a_short_exchange_a_group_of_steps_opens_downward` has the same exposure.

A thumbnail that lands later, while the fold is running, is harmless. The fold keeps its own copy of the old painting, the image box has a fixed size, and the folding block is painted again at its new revision.

## The fix

In `ChatPainter::paint`, call `self.start_fold(canvas)` before the `take_ready` check, and keep it after `rebase`. Folds have to be dropped when the atlas generation changes, because their quads point into the atlas. The fold then takes the block's painting first, and the thumbnail clear drops only the other blocks. Nothing else in the fold changes.

## A deterministic regression test

To land a thumbnail on a chosen frame without sleeping, add a test-only blocking wait to `Thumbs`:

- Add a field `ready: Vec<Answer>` to `Thumbs`, holding answers taken off the channel but not yet handed to the painter. `take_ready` moves `answers.try_iter()` into it and drains it with the logic it has today. When there is nothing to move, nothing is allocated.
- Add `#[cfg(test)] pub fn wait_decoded(&mut self)`, which blocks on `answers.recv()` until `ready.len() == asked.len()`. It returns early when the channel closes, so it cannot hang if the worker never started or died. This is a blocking channel receive, not a sleep.
- Add `#[cfg(test)] pub fn wait_for_thumbnails(&mut self)` on `ChatPainter`, which forwards to it. The tests reach it through `painter.chat_mut()`.

Add a new test in `native_chat.rs`, `a_thumbnail_landing_with_the_click_leaves_the_fold_running`:

- Start from `native()`. Send the long reply and then a second user message with a new image (`late.png`), so its thumbnail is a new request. Then call `add_steps`, whose frame paints the image and asks for the thumbnail.
- Assert `painter.chat().waiting()`, which shows the request is open, then call `wait_for_thumbnails()`.
- Run `fold_tops` and assert what the existing test asserts: the start is at the closed top, and the top moves up through the turn. Without the fix it fails at the `dirty` assert every time. If the image is not painted on the `add_steps` frame (the `waiting` assert fails), add one extra `stage.draw()` before `add_steps`'s measurement, through a local step rather than by changing `add_steps`.

The existing test stays as it is. With the fix it no longer depends on when the worker answers.

## Scope

The changes are only in `chat/paint.rs` (two lines reordered plus the test-only forwarder), `chat/thumbs.rs` (the `ready` field and the test-only wait) and `shell/pointer/tests/native_chat.rs` (the new test). The sleep-based waits in other thumbnail tests are left alone, because other members are working in the native chat panel. The report will mention `wait_for_thumbnails` as a follow-up for them.

## Verification

All commands run from `repos/aura-harness`:

- Run the new test without the fix to confirm it fails, then with the fix.
- Loop the fold tests under load. Run `stress`-style CPU load (for example `cargo test -p aura-desktop` running in parallel), and meanwhile run `cargo test -p aura-desktop --lib native_chat` 50 or more times in a row. Also run the full `cargo test -p aura-desktop` several times.
- Run `cargo fmt --all -- --check`, `cargo clippy -p aura-desktop --all-targets -- -D warnings` and `bash scripts/check_file_size.sh`.
- Add `repos/aura-harness/changelog.d/<branch>.md` with a Fixed entry: a group of steps clicked just as an image thumbnail finishes decoding now folds open or shut over the turn, where before it snapped with no animation.
- Ship with `git_ship`.
