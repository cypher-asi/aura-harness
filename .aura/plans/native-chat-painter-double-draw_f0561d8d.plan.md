---
name: Native chat painter double-draw
overview: Fix the native chat painter so a block repainted from its kept elements draws exactly what a fresh paint draws. The fix is to stop the code box's shade from going in at the front of the whole block's quads. Then turn on RUS283's ignored full-frame test and make the streaming test check the chat area again.
created_at: 2026-12-03T08:10:07Z
author: 2f62716aaf1e6c4660adf8b2a3e76dd699e70e0a33951c393564ddbb448de36a
model: claude/claude-opus-5-5
machine: aura-rus290-2f62
todos:
- id: base
  content: Merge origin/aura/remove-old-grid-chat-path-rus283 into the branch
  status: pending
- id: fix
  content: Insert the code box shade at the code element's own start in chat/code.rs; document the ElementStart rule
  status: pending
- id: unit-test
  content: 'Add a chat/tests.rs test: streamed code reply paints the same layers as a fresh painter'
  status: pending
- id: stream-tests
  content: Un-ignore the native full-frame test, assert kept blocks, restore whole-frame check in the streaming test
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, aura-desktop tests and the file-size check
  status: pending
- id: ship
  content: Write the changelog fragment and git_ship
  status: pending
---

# Native chat painter double-draw

Fix the native chat painter so a block repainted from its kept elements draws exactly what a fresh paint draws. The fix is to stop the code box's shade from going in at the front of the whole block's quads. Then turn on RUS283's ignored full-frame test and make the streaming test check the chat area again.

## Todos

- [ ] Merge origin/aura/remove-old-grid-chat-path-rus283 into the branch
- [ ] Insert the code box shade at the code element's own start in chat/code.rs; document the ElementStart rule
- [ ] Add a chat/tests.rs test: streamed code reply paints the same layers as a fresh painter
- [ ] Un-ignore the native full-frame test, assert kept blocks, restore whole-frame check in the streaming test
- [ ] Run fmt, clippy -D warnings, aura-desktop tests and the file-size check
- [ ] Write the changelog fragment and git_ship

<!-- end of generated header: edit below -->

## What goes wrong

While a reply streams, `Pen::block` in `chat/block.rs` keeps the quads of the elements a new revision shares with the old one. `kept_part` cuts the block's `under` and `over` layers at the `ElementStart` of the first element that changed, and `Painted::lowered_into` draws only the elements on screen, using the same start indices. Both rely on one rule: each element's quads sit between its own start and the next element's start.

`Cursor::code` in `chat/code.rs` breaks that rule. It puts the code box's rounded shade at the front of the whole block (`self.out.under.insert(0, …)`). That moves every quad before it one place later, but the starts already recorded for earlier elements stay the same. Take the streaming test's reply. A paragraph with one inline-code shade is followed by an open code block, so the block's `under` layer is `[box, paragraph shade, code shades…]` while the code element's start says 1. On the next chunk, `kept_part` cuts at 1. It keeps last frame's box and drops the paragraph's shade. Then the new paint puts a second box at the front. As more elements and code blocks arrive, the shifted ranges keep or draw the wrong quads twice. The result is RUS283's brighter inline-code shade and brighter box corners: translucent `colors.surface` quads blended over themselves.

The user's band (`layers.under.splice(0..0, …)` in `Pen::block`) also goes in at the front, but it can't cause this. A user's block is always painted whole, and `lowered_into` sees that the starts don't match the layers and draws the whole block. So it stays as it is.

## The fix

In `Cursor::code`, note `self.out.under.len()` before the element paints anything, and put the box's shade at that index instead of 0. The box still sits under its own language label, line shades and text. The earlier elements' quads keep their indices, so every start stays true. A fresh paint looks the same as before: the only quads whose order changes are earlier elements' quads, and they never overlap the box, so snapshots are unchanged.

To keep it from coming back, add one sentence to the `ElementStart` doc comment: an element adds quads only after its own start, never before it.

## Tests

- Add a unit test in `chat/tests.rs` that streams a reply with inline code and a fenced code block, a few characters at a time, into one `ChatPainter` through `paint_with`. After each chunk, it asserts the layers equal those of a fresh `ChatPainter`. Without the fix it fails once the code block opens. The file grows from 441 lines to about 475, under the 500-line limit.
- In `shell/stream_tests.rs` (from RUS283's branch), remove the `#[ignore]` from `the_native_chat_is_drawn_from_kept_blocks_as_it_would_be_afresh`. Also make it assert that blocks really were kept: after the first frames, the chat painted only a few elements anew (`painter.chat().elements_laid()`), as the chat test does with at most 4.
- RUS283 narrowed `a_streaming_reply_is_drawn_from_kept_rows_as_it_would_be_afresh` to `outside_the_chat` only because of this bug. Make it compare whole frames again, and delete the `outside_the_chat` helper and its clippy allows.

## Branch and ordering

RUS283's branch hasn't landed, and `stream_tests.rs` only exists there. So the build merges `origin/aura/remove-old-grid-chat-path-rus283` into this branch first, and `git_ship` merges main before it ships. `chat/paint.rs` is not touched, so RUS285's change, which runs `start_fold` before the thumbnail clear, isn't affected.

## Checks and changelog

From `repos/aura-harness`, run `cargo fmt --all -- --check`, `cargo clippy -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-desktop` (including the stream tests by name) and `bash scripts/check_file_size.sh`. Then add `repos/aura-harness/changelog.d/native-chat-painter-double-draw-rus290.md` with a Fixed entry: while a reply with code streams in, its inline-code shades and code box corners no longer get brighter than they should.
