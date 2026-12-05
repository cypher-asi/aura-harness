---
name: Sent message scrolls to the top of the chat
overview: When the user sends a message in a channel or agent chat, the chat scrolls so that message heads the view and the reply streams in below it with the view still. Blank rows are added under the end only while they are needed, and a scroll by the user ends the hold.
created_at: 2026-12-04T17:49:32Z
author: 407d78ff4bfee8a6ed503c0950db6689ad844359b91c7c3f434bb72764f4c735
model: claude/claude-opus-5-5
machine: aura-rus369-407d
todos:
- id: start
  content: 'git_start_task: sent message scrolls to top'
  status: pending
- id: app-state
  content: Add app/sent_top.rs (SentTop state, pin_sent_message, fit_chat_scroll, chat_held) and ChatLineCache::last_user_block
  status: pending
- id: wire-grid
  content: Wire fit_chat_scroll into rows.rs layout_rows, pin in send_user_message, drop pin in replace_chat_place
  status: pending
- id: hosted
  content: Add HostedChat::held, set following/held in hand_over_chat, keep held views anchored in desktop scroll::place
  status: pending
- id: tests
  content: Add sent_to_top.rs, native_sent.rs and scroll unit tests; update flush_ends and native_follow tests
  status: pending
- id: docs
  content: Update STYLEGUIDE, desktop-native-chat.md and add the changelog fragment
  status: pending
- id: checks
  content: Run fmt, clippy -D warnings, both crates' tests and the file-size script
  status: pending
- id: ship
  content: git_ship and report behavior to COO2
  status: pending
---

# Sent message scrolls to the top of the chat

When the user sends a message in a channel or agent chat, the chat scrolls so that message heads the view and the reply streams in below it with the view still. Blank rows are added under the end only while they are needed, and a scroll by the user ends the hold.

## Todos

- [ ] git_start_task: sent message scrolls to top
- [ ] Add app/sent_top.rs (SentTop state, pin_sent_message, fit_chat_scroll, chat_held) and ChatLineCache::last_user_block
- [ ] Wire fit_chat_scroll into rows.rs layout_rows, pin in send_user_message, drop pin in replace_chat_place
- [ ] Add HostedChat::held, set following/held in hand_over_chat, keep held views anchored in desktop scroll::place
- [ ] Add sent_to_top.rs, native_sent.rs and scroll unit tests; update flush_ends and native_follow tests
- [ ] Update STYLEGUIDE, desktop-native-chat.md and add the changelog fragment
- [ ] Run fmt, clippy -D warnings, both crates' tests and the file-size script
- [ ] git_ship and report behavior to COO2

<!-- end of generated header: edit below -->

## How it works today

Both front ends scroll the chat by the App's grid rows. `App::scroll_offset` is the number of rows below the view, and 0 means the view follows the end. `renderer/chat_panel/rows.rs::layout_rows` lays out the blocks and the live tail, then calls `App::sync_chat_scroll` (`app/scroll.rs`). That call keeps a scrolled-up view still as lines arrive and clamps the offset. Sending (`app/keys/chat.rs::submit_input`) calls `scroll_chat_to_bottom`, so the sent message sits on the input and the reply pushes it up.

The desktop (`aura-desktop/src/chat/scroll/mod.rs::place`) gets a `HostedChat` with the grid's anchor block and `following`. While following, it lays the blocks up from the bottom. Otherwise it lays them down from the anchor, and it falls back to following when the anchored blocks end above the bottom.

An earlier version (commit 773a315a45) always padded the end so the last prompt reached the top. RUS335 removed it in 8236fbbd09 because it left a permanent blank band. This plan brings the behavior back only right after a send, and only while the space is needed.

## The sent-message hold in the App

A new module `crates/ui/aura-ui-terminal/src/app/sent_top.rs` holds a `SentTop` state in `ChatView` (`app/chat_view.rs`, field `sent`). It has three parts:

- **The hold**: off; waiting for the sent message's block, remembering the key of the last user block from before the send; or holding that block's key.
- **The padding**: how many blank rows are kept after the conversation's end.
- **The last offset**: the `scroll_offset` that the last fit left. If the offset differs at the next frame, the user scrolled.

Its App methods:

- `pin_sent_message` is called at the top of `send_user_message` in `app/keys/chat.rs`. That covers plain sends, `/plan` sends and messages routed to channel members. It is not called for slash commands or the TERMINAL tab. It sets the hold to waiting, remembers the current last user block (from a new `ChatLineCache::last_user_block` in `renderer/chat_lines/doc/source.rs`) and records the current offset. Without that record, the earlier `scroll_chat_to_bottom` would look like a scroll by the user.
- `fit_chat_scroll(content, height, reflowed, gap)` replaces the `sync_chat_scroll` call in `layout_rows` and returns the total rows and the first row on screen. `ChatRows.total` then includes the padding, so the scrollbar and the desktop glide see it. The steps are below.
- `chat_held()` is true while a block is held or padding remains.
- `replace_chat_place` (`app/scroll.rs`) drops the hold when chats switch. It takes the padding out of the place it stores (`lines - pad`, `offset - pad`, saturating), so a chat that comes back opens as it always did.

These are the steps of `fit_chat_scroll`. Each is a small function, to stay under the 50-line limit.

1. If `scroll_offset` is not the recorded offset, the user scrolled (wheel, keys, scrollbar, the glide, or a HISTORY jump). The hold turns off.
2. While waiting, the hold switches to the newest user block once it differs from the one remembered at the send. A message to a busy agent, or a routed channel post, therefore lands when it shows.
3. While holding, the block's row comes from `row_of`. If the block is gone, the hold turns off. Otherwise the top is `row - gap`, the same row a HISTORY jump uses, so the desktop anchor is the block itself. The padding is `(top + height).saturating_sub(content)`, the offset is `total - height - top`, and `line_count` is set to the total. A short conversation gets the blank space it needs. A long reply grows below the fold with the offset rising, so the view never jumps to the end.
4. When nothing is held, the padding can only shrink. It becomes `min(pad, last_start + height - content)`, so only rows still on screen stay. It is 0 after a reflow or on the TERMINAL tab. Then `sync_chat_scroll(content + pad, ...)` runs as today, and its offset adjustment keeps the view still while the padding goes away.
5. The resulting offset is recorded.

With nothing sent, the hold is off and the padding is 0, so the behavior is exactly as today when opening a chat, switching chats or receiving messages.

## Handing it to the desktop

`HostedChat` (`view/chat/mod.rs`) gets `pub held: bool`, documented as "the view stays where the grid put it, the anchor at its top, even when the blocks end above the bottom". In `app/host_chat.rs::hand_over_chat`, `following` becomes `scroll_offset == 0 && !held` and `held` is set from `chat_held()`. In `aura-desktop/src/chat/scroll/mod.rs::place`, a held view returns the anchored placement without falling back to following, and the module docs explain why. The test helper `chat_of` in `chat/scroll/tests.rs` sets `held: false`.

On the desktop, the sent message sits one gap under the body's top, as a HISTORY jump does. In a brand-new chat it sits on the top. The working line follows the reply as it does now.

## Tests

- New `renderer/tests/sent_to_top.rs`, with a `mod` line in `renderer/tests/mod.rs`, for the grid:
  - In a short chat, the sent message's frame is on the body's second row and the rest is blank.
  - In a long chat (40 notes, scrolled up), the message goes to the top and a 40-line streamed reply never moves it. "lines below" appears once the reply passes the bottom.
  - When the user scrolls up 3 rows mid-stream, the same rows stay on screen as the reply grows.
  - When the user scrolls to the top and back down to the end, the last line sits on the body's last row, with no gap left.
  - In a channel's coordinator chat, a message routed to a member lands at the top once its post arrives.
- `renderer/tests/flush_ends.rs`: the two tests that asserted "sending follows the end" (`a_sent_message_follows_the_end_flush_to_the_bottom`, `a_streaming_reply_runs_flush_against_the_bottom`) are rewritten. They now scroll to the end after sending, then keep their flush-to-the-bottom checks, so those still cover the end.
- `aura-desktop/src/chat/scroll/tests.rs`: a held view places from the anchor even when its blocks end above the bottom, and a view that is not held still falls back as before.
- New `aura-desktop/src/shell/pointer/tests/native_sent.rs` (registered in `tests/mod.rs`): on the real painter, sending in the short `native()` chat and in `with_notes()` puts the sent block's top within a gap of the body's top, and it stays there over 60 streamed lines. In `native_follow.rs`, `a_sent_message_and_its_streaming_reply_keep_to_the_bottom` is replaced by the new file. `the_end_holds_after_resizing...` scrolls down to the end first.
- Run the whole suites of both crates to catch other tests that assumed sending follows the end, and update any that do.

## Docs and changelog

- In `crates/ui/aura-ui-terminal/STYLEGUIDE.md`, the "Sending" bullet describes the new behavior, and "Flush ends" gets an exception for the blank space under a message just sent.
- `docs/desktop-native-chat.md` gets a row in the landed table saying a sent message heads the view again, padded only while needed.
- A changelog entry goes in `repos/aura-harness/changelog.d/sent-message-scrolls-to-top-of-chat-rus369.md`, with a `###` title and `##### Changed`.

## Checks and landing

From `repos/aura-harness`, run:

- `cargo fmt`
- `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`
- `cargo test -p aura-ui-terminal`
- `cargo test -p aura-desktop`
- `bash scripts/check_file_size.sh`

Then land the change with `git_ship`. RUS365 works on the same scroll code, so conflicts are likely in `flush_ends.rs`, `native_follow.rs` and `scroll/mod.rs`. Resolve them if the queue warns.

## What could go wrong

- Another code path may change `scroll_offset` between frames without the user (for example `cmd_load_conversation` setting it to 0). Such a change would end the hold early. That is the safe direction: the chat simply follows the end as it does today.
- A message sent to a busy agent lands at the top only when the agent shows it, which can be well after the send. A scroll before then cancels it.
