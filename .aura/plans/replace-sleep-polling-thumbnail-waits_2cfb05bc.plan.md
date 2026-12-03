---
name: Replace sleep-polling thumbnail waits
overview: Base the branch on RUS284's IME branch, merge in RUS285's `wait_for_thumbnails()`, and switch every test that waits for a thumbnail from sleeping and polling to that blocking helper, so none of them sleep.
created_at: 2026-12-03T17:50:37Z
author: 949c3633ebdacdf572e7efd51cd6604624627b3281ca6f66194d85a8fa065c0f
model: claude/claude-opus-5-5
machine: aura-rus295-949c
todos:
- id: branch
  content: Reset branch to rus284 and merge rus285 (wait_for_thumbnails)
  status: pending
- id: helper
  content: Add Stage::land_thumbnails (shell/tests.rs, or pointer/tests/support.rs if over 500 lines)
  status: pending
- id: tests
  content: Switch native_chat, native_input, snapshot native_chat and thumbs.rs wait off sleeps
  status: pending
- id: verify
  content: fmt, clippy, file-size check, run thumbnail/native tests ~20 times incl. parallel load
  status: pending
- id: ship
  content: Add changelog.d entry, git_ship, report to COO2
  status: pending
---

# Replace sleep-polling thumbnail waits

Base the branch on RUS284's IME branch, merge in RUS285's `wait_for_thumbnails()`, and switch every test that waits for a thumbnail from sleeping and polling to that blocking helper, so none of them sleep.

## Todos

- [ ] Reset branch to rus284 and merge rus285 (wait_for_thumbnails)
- [ ] Add Stage::land_thumbnails (shell/tests.rs, or pointer/tests/support.rs if over 500 lines)
- [ ] Switch native_chat, native_input, snapshot native_chat and thumbs.rs wait off sleeps
- [ ] fmt, clippy, file-size check, run thumbnail/native tests ~20 times incl. parallel load
- [ ] Add changelog.d entry, git_ship, report to COO2

<!-- end of generated header: edit below -->

## Where things stand

Thumbnails are decoded on a worker thread (`crates/surface/aura-desktop/src/chat/thumbs.rs`). The painter and the input strip both request them through the same `ChatPainter` `Thumbs` (`chat/attach.rs` uses `get`, `chat/input.rs` uses `get_by`), and each frame picks up what's ready with `take_ready`. Four tests wait for that worker by looping up to 500 times with a 2 ms `std::thread::sleep`:

- `a_sent_images_thumbnail_is_decoded_and_painted` in `src/shell/pointer/tests/native_chat.rs`
- `a_waiting_images_thumbnail_is_painted_in_the_strip` in `src/shell/pointer/tests/native_input.rs`
- `the_native_chat_paints_messages_code_and_attachments` in `src/shell/snapshot/native_chat.rs`
- the private `wait` helper in `chat/thumbs.rs`'s own unit tests. COO2 didn't list this one, but it is a thumbnail wait that sleeps, so it changes too.

`wait_for_thumbnails()` is only on `aura/flaky-native-chat-fold-test-2-rus285`. It is not on main or on `aura/fix-native-chat-ime-bugs-2-rus284`. It adds `Thumbs::wait_decoded` (`#[cfg(test)]`): a blocking `recv` until every requested key has an answer. The answers are parked in a new `ready` buffer, so the next `take_ready` (the next frame) picks them up. `ChatPainter::wait_for_thumbnails` wraps it. The approach is deterministic: no timing, and the worker thread is never raced.

## Branch setup

My task branch has no commits of its own yet. Reset it to `origin/aura/fix-native-chat-ime-bugs-2-rus284`, then `git merge --no-edit origin/aura/flaky-native-chat-fold-test-2-rus285`. `git merge-tree` shows the two merge cleanly. RUS284 doesn't touch `paint.rs`, `thumbs.rs` or `pointer/tests/native_chat.rs`.

## One helper on Stage

Each of the three shell tests ends up doing the same three steps: block until the requested thumbnails are decoded, mark the shell dirty, and draw the frame that picks them up. Put that on the shared test `Stage` as one method:

```rust
/// Block until the thumbnails asked for are decoded and draw the frame
/// that takes them, so a test sees them painted without sleeping.
pub fn land_thumbnails(&mut self) {
    self.shell.painter.chat_mut().wait_for_thumbnails();
    self.shell.dirty = true;
    self.shell.frame(self.now);
    assert!(!self.shell.painter.chat().waiting(), "none asked again");
}
```

The method goes in `src/shell/tests.rs` next to `pass`. That file is at 489 lines, so if `scripts/check_file_size.sh` puts it over 500, the method goes in `src/shell/pointer/tests/support.rs` as `pub(crate)` instead. Inherent methods can be called anywhere in the crate, and `Stage` already has impls spread across test modules (`snapshot/fixtures.rs`, `pointer/tests/support.rs`). The final assert does two jobs. It extends the helper for the case where a decoded thumbnail would trigger a new request. It also turns a missed thumbnail into a deterministic failure rather than a silent pass.

## Changing each test

- **`native_chat.rs`** (`a_sent_images_thumbnail_is_decoded_and_painted`): replace the loop with `stage.land_thumbnails();`. The existing `dirty = true` and `frame` that build the scene stay as they are.
- **`native_input.rs`** (`a_waiting_images_thumbnail_is_painted_in_the_strip`): the old loop drew once before its first `waiting()` check, because the strip's image may only be requested on the frame after `pending_thumbs` is set. Keep one `stage.shell.dirty = true; stage.draw();` before the wait, assert `waiting()` so we know the strip's image was requested, then call `stage.land_thumbnails();`. `Duration` arrives through the glob import, so removing its use leaves no unused import.
- **`snapshot/native_chat.rs`**: replace the loop with `h.land_thumbnails();` before `snapshot(...)`. The `native_input` snapshot test in the same file never waited and stays out of scope.
- **`chat/thumbs.rs` unit tests**: the `wait` helper becomes `thumbs.wait_decoded(); thumbs.take_ready(); assert!(!thumbs.waiting(), "no thumbnail came");`.

After the change, `git grep -n "sleep" -- '*thumbs*' '*native_chat*' '*native_input*'` under `crates/surface/aura-desktop/src` should return nothing.

## Checking it

Run from `repos/aura-harness`:

- `cargo fmt`
- `cargo clippy -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-desktop thumbnail` and `cargo test -p aura-desktop native_` (they cover the four tests plus RUS285's fold test), then rerun those filters in a loop of about 20 runs, including one round with `--test-threads=16` under parallel load, to show they don't flake.
- `cargo test -p aura-desktop` once in full.
- `bash scripts/check_file_size.sh`

## Changelog and shipping

Add `repos/aura-harness/changelog.d/replace-sleep-polling-thumbnail-waits-rus295.md` with a short "Fixed" entry: the desktop thumbnail tests now block on the decoder instead of sleeping and polling. Then `git_ship`, and send COO2 a short report. That report should say the branch carries RUS284's and RUS285's commits, so it lands after them or carries them in.

## Decisions

- The `thumbs.rs` unit test helper also stops sleeping, because the goal is that no thumbnail wait sleeps.
- `shell/window/tests.rs` and `chat/tests.rs` still have other sleeps, but those are timing and clock tests, not thumbnail waits, so they stay out of scope.
- The new `land_thumbnails` helper is built on `wait_for_thumbnails()`; `wait_for_thumbnails()` itself is left unchanged.
