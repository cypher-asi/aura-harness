---
name: Chat edge gaps inside the scroll and sent message to the top
overview: Give every chat view a one-gap blank at the top and bottom that lives inside the scrolled content, so the chat still scrolls full bleed. A sent message rests one gap under the top with its reply filling the held-open space below, and the view hands over to follow-with-gap once the reply overflows.
created_at: 2026-12-05T00:40:17Z
author: 44e4438b47b52e0f7ab8ef06a402d493e125a2f6ba2e311b904f080717232323
model: claude/claude-opus-5-5
machine: aura-rus405-44e4
todos:
- id: start
  content: 'git_start_task: chat edge gaps and sent to top'
  status: pending
- id: repro
  content: Run sent_to_top and native_sent on main; find why a sent message stays at the input and add a failing test
  status: pending
- id: grid-gaps
  content: 'Grid: gap above every block (row_of, block_at_row, time_due, push_blocks, BlockHits) and gap rows after the end; label ignores them'
  status: pending
- id: hold-follow
  content: 'sent_top.rs: Hold::Followed, overflow switches to follow; HostedChat::sent set in hand_over_chat'
  status: pending
- id: native-gaps
  content: 'Desktop scroll::place: first block''s gap, Scroll::end_gap, sent-block pixel rule; paint.rs working line floor'
  status: pending
- id: grid-tests
  content: 'Grid screen tests: edge_gaps.rs, sent_to_top.rs, channel_scroll.rs (coordinator and member), TERMINAL flush'
  status: pending
- id: native-tests
  content: 'Desktop tests: native_edges gaps and partway reach, native_sent overflow handover, scroll unit tests, native_follow'
  status: pending
- id: suites
  content: Run both crates' full suites and fix tests that assumed flush ends
  status: pending
- id: docs
  content: STYLEGUIDE Edge gaps and Sending, desktop-native-chat.md, changelog fragment
  status: pending
- id: checks
  content: cargo fmt, clippy -D warnings, both crates' tests, check_file_size.sh
  status: pending
- id: ship
  content: 'git_ship and report to COO2: resting position, views changed, repro finding'
  status: pending
---

# Chat edge gaps inside the scroll and sent message to the top

Give every chat view a one-gap blank at the top and bottom that lives inside the scrolled content, so the chat still scrolls full bleed. A sent message rests one gap under the top with its reply filling the held-open space below, and the view hands over to follow-with-gap once the reply overflows.

## Todos

- [ ] git_start_task: chat edge gaps and sent to top
- [ ] Run sent_to_top and native_sent on main; find why a sent message stays at the input and add a failing test
- [ ] Grid: gap above every block (row_of, block_at_row, time_due, push_blocks, BlockHits) and gap rows after the end; label ignores them
- [ ] sent_top.rs: Hold::Followed, overflow switches to follow; HostedChat::sent set in hand_over_chat
- [ ] Desktop scroll::place: first block's gap, Scroll::end_gap, sent-block pixel rule; paint.rs working line floor
- [ ] Grid screen tests: edge_gaps.rs, sent_to_top.rs, channel_scroll.rs (coordinator and member), TERMINAL flush
- [ ] Desktop tests: native_edges gaps and partway reach, native_sent overflow handover, scroll unit tests, native_follow
- [ ] Run both crates' full suites and fix tests that assumed flush ends
- [ ] STYLEGUIDE Edge gaps and Sending, desktop-native-chat.md, changelog fragment
- [ ] cargo fmt, clippy -D warnings, both crates' tests, check_file_size.sh
- [ ] git_ship and report to COO2: resting position, views changed, repro finding

<!-- end of generated header: edit below -->

## How the chat scrolls today

Every chat view goes through one path. That covers a channel's coordinator chat, a member's CHAT tab and the terminal UI. The grid lays the rows out in `aura-ui-terminal/src/renderer/chat_panel/rows.rs::layout_rows`, and the scroll position comes from `App::fit_chat_scroll` (`app/sent_top.rs`). In the desktop, `aura-desktop/src/chat/paint.rs` draws the blocks in pixels. It places them with `chat/scroll/mod.rs::place`, using the grid's anchor, `following` and `held` from `HostedChat`. The TERMINAL tab uses the same `render_chat_lines`, but with `block_gap() == 0`.

RUS335 (8236fbbd09) made both ends flush, so there is no gap at all. The first block is on the body's top edge and the last block sits on the input. RUS369 (0ba2ed68b3, on main) added the sent-message hold. It keeps the message one gap under the top, but the reply then runs past the bottom and the view never follows it. The user wants three changes:

- A blank gap at each end that is part of the scrolled content. Scrolled partway, text still reaches the header edge and the input or TO-DO edge, and is clipped there.
- Sent-to-top as in Cursor, with the space held open.
- A handover to follow-with-gap once the reply overflows.

The user says a sent message "stays down by the input". So the first step reproduces that on current main before changing anything (see the last section).

## Decisions

- **Gap size.** Both edge gaps are one block gap: one row in the grid, and `Spacing::gap` (one cell height) in the desktop. That is the same blank that separates two messages, so the top gap, the bottom gap and the gaps between messages all match.
- **Where the sent message rests.** It sits one gap under the body's top. That is exactly where the first message sits when the chat is scrolled to the very top, and where a HISTORY jump puts a block. So "near the top" reuses the top gap instead of adding a new constant. A new chat and a long one put it in the same place.
- **When follow takes over.** Follow starts on the frame the conversation's end plus the bottom gap would pass the body's bottom with the message held. At that moment the held view and the follow view differ only by the overflowing rows, so nothing jumps. The message scrolls up one row per new line, and the last line stays one gap above the input.
- **Views changed.** The channel chat, the member chat panel and the terminal UI's chat all get both gaps, because they share `render_chat_lines` and `chat::paint`. The TERMINAL tab (shell output) stays flush to its prompt. Its gap is 0 by design, like a real terminal's scrollback. Since the gaps derive from `block_gap`, that falls out with no special case.

## Edge gaps as content, in the grid

Every block gets its gap above it, the first block included. The blank row at the top is then just the first block's gap. Row 0 is blank, blocks start at row `gap`, and a HISTORY jump's `row - gap` still lands on the gap. Change the `if i > 0 { row += gap }` guard so it always adds the gap in:

- `renderer/chat_lines/mod.rs::row_of`
- `renderer/chat_lines/doc/source.rs::block_at_row`
- `renderer/chat_lines/header.rs::time_due`
- `renderer/chat_panel/visible.rs::push_blocks`
- `renderer/chat_panel/rows.rs::BlockHits::collect`

Fix the doc comments that say "between blocks". `tail_gap` stays the same.

At the bottom, `layout_rows` adds `gap` blank rows after the content's end (`content = tail_start + tail.lines.len() + gap`, when there is any content). Following the end, the last line, or the working line, then sits one gap above the input. Scrolled up, those rows are ordinary content that scrolls away, so text runs flush to the edges. The "↓ N lines below" label (`chat_panel/mod.rs`) leaves those blank rows out of its count and hides at 0, so it never counts blank rows.

## Edge gaps as content, in the desktop

In `chat/scroll/mod.rs`:

- `from_anchor` and `over_anchor` give the first block its gap above it, as the grid now does. Scrolled to the top (anchor share 0), the first block starts one gap under the rims' top. Scrolled partway, blocks are placed from the real `scroll.top`, so they run up to the header's stroke.
- `Scroll` gets an `end_gap: f32`, set to `space.gap` in `paint/ride.rs::window`. `follow` lays the blocks up from `bottom - end_gap`, and lifts a short chat to `top + gap`. `place` compares the anchored end with `end + end_gap` before it falls back to following.
- In `paint.rs`, the working line's floor becomes `bottom - end_gap - tail`.
- Clipping stays on `Rims`, so the full-bleed strokes behaviour from `chat::rims` is untouched.
- Update the module docs, which now promise "flush" ends.

## Sent message: hold, then follow

In `app/sent_top.rs`, `Hold` gains `Followed(u64)`: the hold is over and the view follows, but the message just sent is still remembered. `fit_chat_scroll` changes as follows:

- `Hold::On(key)`: `top = row_of(key) - gap`, as now. If `top + height >= content` (content now includes the bottom gap), `hold_at` keeps the message at the top and pads the end, as now. Otherwise the reply has overflowed. The hold becomes `Followed(key)`, the padding goes to 0, `scroll_offset` is set to 0, and `sync_chat_scroll` follows the end.
- `Followed` scrolls like `Off`, and `chat_held()` is false for it. Like `On`, it ends on any scroll by the user (an offset change this module did not make), on a chat switch (`take_sent_pad`), on End, or on the next send.
- A message taller than the body overflows on its first frame, so the view follows its end. It still comes into view.
- `pin_sent_message` keeps working from any scroll position, so a user who scrolled up still sees the new message.

The desktop wraps text in its own pixel heights, so its overflow can come a few lines before or after the grid's. To stop the message dropping when the grid starts following earlier than the pixels do, `HostedChat` gets `pub sent: Option<u64>`. It holds the key while the hold is `On` or `Followed`, and `hand_over_chat` sets it. In `scroll::place`, a view with `sent` set first places the blocks from that block, its gap at the top. If they end, plus `end_gap`, at or above the bottom, the message stays where it is. Otherwise the view follows. The switch is decided in pixels, so it is smooth in the desktop too. Views without `sent` keep the current rules.

## Screen-level tests

The grid tests go in `aura-ui-terminal/src/renderer/tests/`:

- Rename `flush_ends.rs` to `edge_gaps.rs`, and register it in `tests/mod.rs`. Scrolled to the top, the body's first row is blank and the first message starts on the second row. Scrolled partway (for example 3 rows from the top), the body's first row holds message text, so content reaches the header edge. At the end, the last line is one row above the body's last, which is blank. A short chat starts under the top gap. A streaming reply, once following, keeps its last line one row above the bottom.
- In `sent_to_top.rs`, add these tests: the sent message's first row is on body row `gap`, after sending from a short chat, a long chat and a chat scrolled up. A reply streams in below it, with the rows under it blank until it fills them. Once the reply overflows, `scroll_offset` is 0 and the last reply line is one row above the bottom. No frame moves the message by more than the rows the reply added. Replace the old "runs on past the bottom without following" assertion.
- In `app/tests/channel_scroll.rs`, a routed channel post comes to the top, and a member's chat shows the top gap. Add one test each for the coordinator chat and for a member's CHAT tab.
- Add a TERMINAL tab test: its output stays flush to its prompt.

The desktop tests use the real painter, in `aura-desktop/src/shell/pointer/tests/`:

- In `native_edges.rs`, replace `the_first_and_last_blocks_sit_on_the_edges` with two tests. One checks a gap of `cell.height` at each end, scrolled to the top and at the end. The other scrolls partway and asserts a block covers the pixel just under the top stroke and just over the bottom stroke. `assert_on_the_lines` keeps its stroke checks.
- In `native_sent.rs`, the sent message heads the view (one gap under the top) in a short and a long chat. Reply lines land under it while the message stays put. Once the reply overflows in pixels, `view.following` is true, the last block ends `end_gap` above the body's bottom, and the message moves up by no more than the reply grew in any frame.
- Update `chat/scroll/tests.rs` unit tests for `from_anchor`, `follow` and `end_gap`, plus the `sent` rule. Update `native_follow.rs` where it asserts the end is flush.
- Update `app/sent_top/tests.rs` for `Followed`.

Run both crates' whole suites. Fix any other test that assumed the first block on row 0 or the end on the last row, by expecting the gap, not by removing the check.

## Docs, changelog, checks

- In `aura-ui-terminal/STYLEGUIDE.md`, rewrite **Flush ends** as **Edge gaps**: one gap at each end, inside the scroll, and the TERMINAL tab is flush. Rewrite **Sending**: rest one gap under the top, the held-open space, follow with the gap once it overflows, and that a user scroll lets go. Update the desktop paragraph near line 1704.
- Add a row to `docs/desktop-native-chat.md`.
- Add the changelog entry `repos/aura-harness/changelog.d/gap-below-the-last-chat-message-rus405.md` (`###` title, `##### Changed`).
- From `repos/aura-harness`, run `cargo fmt`, `cargo clippy -p aura-ui-terminal -p aura-desktop --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-desktop` and `bash scripts/check_file_size.sh`. `rows.rs` (436 lines) and `paint.rs` (446 lines) are near the 500-line limit. Put any new helpers in sibling modules.

## Reproduce "stays down by the input" first

Before editing, run `cargo test -p aura-ui-terminal --lib sent_to_top` and `cargo test -p aura-desktop --lib native_sent` on main. If they fail, find the regression among the later changes: the Slack-style rows (d17d776225, e6a16a633d) and the to-do drawer ride (de9633a85b) both touched this code. If they pass, check the paths those tests do not cover:

- A member's CHAT tab opened from MEMBERS.
- A channel post the user sends.
- The desktop's own submit route into `send_user_message`.

Add a test for any path that misses `pin_sent_message`. If everything passes, the user's build likely predates RUS369; say so in the report.

## What could go wrong

- Moving every block down by the top gap changes many row-indexed tests. That is expected churn, but check each one for a real off-by-one in hits (links, toggles, copy buttons). Those are now counted from a row that includes the top gap.
- The grid and the pixels decide overflow separately. `HostedChat::sent` keeps the desktop on its own pixel rule, but the scrollbar can disagree by a row or two for a frame. That is cosmetic.
