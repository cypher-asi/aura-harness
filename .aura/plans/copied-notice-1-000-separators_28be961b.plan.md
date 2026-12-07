---
name: 'Copied notice: 1,000 separators'
overview: Make the "Copied N characters" notice group its count with commas (Copied 12,345 characters) through the shared `format_count`, in both the terminal UI and the desktop app, and leave the copied text itself exactly as the chat shows it.
created_at: 2026-12-06T05:21:54Z
author: 12c77600eb70f9082415f5750647cbc9146dc5d49c46e6efca7d95172fe52467
model: claude/claude-opus-5-5
machine: aura-rus594-12c7
todos:
- id: start
  content: git_start_task copied-notice-thousands
  status: pending
- id: fix
  content: Format chars with format_count in notify_copied, with the amounts comment
  status: pending
- id: tests
  content: Add terminal notice + unchanged-copy tests and desktop notice test
  status: pending
- id: changelog
  content: Write changelog.d fragment
  status: pending
- id: verify-ship
  content: fmt, clippy, tests for both crates, then git_ship
  status: pending
---

# Copied notice: 1,000 separators

Make the "Copied N characters" notice group its count with commas (Copied 12,345 characters) through the shared `format_count`, in both the terminal UI and the desktop app, and leave the copied text itself exactly as the chat shows it.

## Todos

- [ ] git_start_task copied-notice-thousands
- [ ] Format chars with format_count in notify_copied, with the amounts comment
- [ ] Add terminal notice + unchanged-copy tests and desktop notice test
- [ ] Write changelog.d fragment
- [ ] fmt, clippy, tests for both crates, then git_ship

<!-- end of generated header: edit below -->

## What I found

All of the app's copy paths end in the same place. That includes the chat's selection, the message menu's Copy, the desktop's native chat selection, code and row copy buttons, notices and members' reports. Each one queues text in `select.copy_pending_text` or asks for a grid copy. `App::take_copy_text` then hands the text over, and `App::notify_copied` in `crates/ui/aura-ui-terminal/src/app/view_state.rs` shows the toast. The desktop goes through the same `notify_copied`, by way of `Shell::copied` in `crates/surface/aura-desktop/src/shell/replies.rs`.

The chat shows a message's numbers exactly as they were written. Neither front end's renderer adds separators (there is no digit grouping in `view/chat` or the markdown renderer). So copied text already matches the screen, and rewriting numbers on the clipboard would make it differ. It would also change data people paste somewhere else, such as code, CSV, ports and ids.

The one copy output that breaks the app's number rule is the notice. `format_count` in `crates/ui/aura-ui/src/format.rs` says "every count the app shows a person goes through this". The paste notice already uses it (`app/paste.rs`), but `notify_copied` formats `{chars}` raw: `Copied 12345 characters` and `Copied the code (12345 characters)`. That message is the "copied message" this change fixes.

## The change

- In `notify_copied`, format `chars` with `format::format_count` (already re-exported as `crate::app::format`), converting `usize` to `u64` with `u64::try_from(chars).unwrap_or(u64::MAX)` as `paste.rs` does. Both forms change: `Copied 12,345 characters` and `Copied the code (1,234 characters)`. The singular `Copied 1 character` stays.
- Add a short comment saying which numbers are treated as amounts: only the count of characters in the notice. The copied text is never rewritten, because the chat shows message numbers as written. Years, PR and queue numbers, hashes, versions, ports, ids, times and code all stay as they were.
- Nothing changes in the menus. That keeps this change clear of RUS583's Reply work in `shell/pointer/chat.rs` and the terminal renderer.

## Tests

- Terminal: in `crates/ui/aura-ui-terminal/src/app/tests/notices.rs`, add a table-driven test of `notify_copied` covering 1, 999, 1,000, 12,345 and 1,234,567 characters, plus the labelled form (`Copied the code (1,234 characters)`). Also assert that `copy_chat_text` hands `take_copy_text` the text unchanged, so a message reading `1000 files, port 8080` copies as written.
- Desktop: in `crates/surface/aura-desktop/src/shell/pointer/tests/chat_select.rs`, add a test that calls `stage.shell.copied(12_345, Ok(()))`, settles the notice, draws, and asserts that the window's text reads `Copied 12,345 characters`.

## Shipping

- Add `repos/aura-harness/changelog.d/<branch>.md` with a Fixed entry.
- From `repos/aura-harness`, run `cargo fmt`, then `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, then `cargo test -p aura-ui-terminal notices` and `cargo test -p aura-desktop chat_select`. Then run `git_ship`.
