---
name: Pin the clock of the streaming-reply chat test
overview: Make `the_chat_shows_a_streaming_reply_as_it_will_once_it_is_done` deterministic by sending its messages at a fixed time and reading headers at it, the same root cause and fix as RUS455's highlighting test.
created_at: 2026-12-05T06:28:35Z
author: 4e2d13cc7f2cf156db28153e10f3ad4ff18af59463d7beb6125856cdc2cb4e50
model: claude/claude-opus-5-5
machine: aura-rus463-4e2d
todos:
- id: before-bin
  content: Build the unfixed lib test binary and copy it aside
  status: pending
- id: repro
  content: 'Reproduce: back-to-back single-test loops across minute boundaries, plus parallel full-crate stress, on the old binary'
  status: pending
- id: fix
  content: Expose clock/sent/pinned_cache pub(super) and use them in stream/tests.rs
  status: pending
- id: verify
  content: Rebuild and repeat both stress runs on the fixed binary
  status: pending
- id: checks
  content: fmt, clippy -D warnings, crate tests, check_file_size.sh
  status: pending
- id: changelog
  content: Add changelog.d/flaky-chat-streaming-reply-test-rus463.md
  status: pending
- id: ship
  content: git_ship and report counts and other flaky tests
  status: pending
---

# Pin the clock of the streaming-reply chat test

Make `the_chat_shows_a_streaming_reply_as_it_will_once_it_is_done` deterministic by sending its messages at a fixed time and reading headers at it, the same root cause and fix as RUS455's highlighting test.

## Todos

- [ ] Build the unfixed lib test binary and copy it aside
- [ ] Reproduce: back-to-back single-test loops across minute boundaries, plus parallel full-crate stress, on the old binary
- [ ] Expose clock/sent/pinned_cache pub(super) and use them in stream/tests.rs
- [ ] Rebuild and repeat both stress runs on the fixed binary
- [ ] fmt, clippy -D warnings, crate tests, check_file_size.sh
- [ ] Add changelog.d/flaky-chat-streaming-reply-test-rus463.md
- [ ] git_ship and report counts and other flaky tests

<!-- end of generated header: edit below -->

## Why the test fails

The test in `crates/ui/aura-ui-terminal/src/renderer/chat_lines/stream/tests.rs` streams a reply into a `ChatLineCache` five characters at a time and, after each chunk, compares the reply's block with a fresh cache laid out from a finished copy of the reply. Every block that opens a group carries a header line, `Assistant 8:31 PM`, showing its message's time to the minute and read at the cache's clock.

Both sides use the real clock. The streaming reply is made once with `Message::new` (stamped `Utc::now()` at the start), but the finished copy `done` is made with `Message::new` again on every iteration, so it is stamped later. Both caches also read their headers at `chrono::Local::now()`. When a minute turns between the reply being created and any later `done` (about 100 iterations, each laying the whole reply out from scratch, which is slow under three parallel full-crate runs), the header lines read different minutes and `assert_eq!(shown.lines, whole.lines)` fails. A turn of the day would also change the date shown. This matches RUS457's 2 failures in 150 runs and is the same flake RUS455 fixed in `chat_lines/tests.rs` (commit `2f4e67f7c4`).

Background highlighting is not involved: `syntax::highlight_later` is thread-local and off on test threads, so both caches highlight before drawing. The app is right; the test compares a message with a different message.

## The fix

The test should compare the streaming reply with the same message finished, at one fixed time. `chat_lines/tests.rs` already has the helpers for this: `clock()` (27 Nov 2024, 20:31:00, one hour east), `sent(role, text)` stamping a message at it, and `pinned_cache()` returning a cache whose headers read at it.

- Make `clock`, `sent` and `pinned_cache` in `chat_lines/tests.rs` `pub(super)` so the sibling `stream::tests` module can use them, and widen `clock`'s doc comment from "the highlighting tests" to the chat_lines tests that compare chats laid out apart. Three visibility changes only, to keep clear of RUS461's chat_lines work.
- In `stream/tests.rs`, import them with `use super::super::tests::{pinned_cache, sent};` and build the user message, the reply and each `done` with `sent`, and both caches (`cache` and `fresh`) with `pinned_cache()`. No assertion changes and no sleeps.

## Reproduce first, then show it stays fixed

Before editing, build the crate's test binary (`cargo test -p aura-ui-terminal --lib --no-run`) and copy it aside as the "before" binary.

- Forced timing: run only this test back to back (`<bin> --exact renderer::chat_lines::stream::tests::the_chat_shows_a_streaming_reply_as_it_will_once_it_is_done`), three loops side by side for about three minutes. Back-to-back runs straddle each minute boundary, so the old binary should fail around once per loop per minute; the new one must not fail at all.
- Stress: three parallel loops of the full crate's lib tests (`<bin>` with no filter), the same number of runs before and after (size chosen from the measured run time, aiming for about 60 to 90 runs each), counting failures and noting any other test that fails.

Then apply the fix, build the "after" binary and repeat both runs.

## Checks and shipping

- `cargo fmt --all -- --check`, `cargo clippy -p aura-ui-terminal --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, and `bash scripts/check_file_size.sh`, all from `repos/aura-harness`.
- Changelog fragment `repos/aura-harness/changelog.d/flaky-chat-streaming-reply-test-rus463.md` with a `### ` title and a `##### Fixed` note, in the style of `flaky-chat-lines-reply-highlight-test-rus455.md`.
- Ship with `git_ship` from the current branch `aura/flaky-chat-streaming-reply-test-rus463`, which is already fresh off main.
- Report the before and after counts and any other flaky test seen.
