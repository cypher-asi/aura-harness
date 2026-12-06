---
name: Chat full-bleed bottom with a scrolling runway
overview: Drop the fixed blank margin between the chat and the line over the input or to-do drawer, and end the scrollable chat with a large blank runway instead. The runway is always at least half a viewport tall, and tall enough that the latest sent message can sit at the top. Sending then becomes "scroll to the end", and the sent message lands at the top in both the terminal UI and the desktop app.
created_at: 2026-12-05T06:26:53Z
author: ea1182a49988348f328b4e369ebfcc2357b6334e7e20c6c544c882836cc58f78
model: claude/claude-opus-5-5
machine: aura-rus461-ea11
todos:
- id: branch
  content: Start the task branch with git_start_task
  status: pending
- id: grid-runway
  content: 'Replace app/sent_top.rs with app/runway.rs: runway rows, fit_chat_scroll, send scrolls to end'
  status: pending
- id: grid-margin
  content: Remove the grid bottom margin and pass content+runway to land_chat_jump
  status: pending
- id: grid-cleanup
  content: Drop hold/pad state, HostedChat held/sent, following = offset 0
  status: pending
- id: desktop
  content: 'Desktop: no floor cut, Scroll.runway, follow lifts latest user block, drop under_sent'
  status: pending
- id: tests-grid
  content: Rewrite runway unit tests, chat_edge_gaps.rs and sent_to_top.rs on a pinned clock
  status: pending
- id: tests-desktop
  content: Update desktop scroll, ride and native_* tests for full bleed and runway
  status: pending
- id: fix-suite
  content: Run both crate suites and fix tests that assumed the end on the bottom
  status: pending
- id: docs
  content: Update STYLEGUIDE, desktop-native-chat.md and add the changelog.d entry
  status: pending
- id: checks-ship
  content: fmt, clippy -D warnings, tests, check_file_size.sh, then git_ship
  status: pending
---

# Chat full-bleed bottom with a scrolling runway

Drop the fixed blank margin between the chat and the line over the input or to-do drawer, and end the scrollable chat with a large blank runway instead. The runway is always at least half a viewport tall, and tall enough that the latest sent message can sit at the top. Sending then becomes "scroll to the end", and the sent message lands at the top in both the terminal UI and the desktop app.

## Todos

- [ ] Start the task branch with git_start_task
- [ ] Replace app/sent_top.rs with app/runway.rs: runway rows, fit_chat_scroll, send scrolls to end
- [ ] Remove the grid bottom margin and pass content+runway to land_chat_jump
- [ ] Drop hold/pad state, HostedChat held/sent, following = offset 0
- [ ] Desktop: no floor cut, Scroll.runway, follow lifts latest user block, drop under_sent
- [ ] Rewrite runway unit tests, chat_edge_gaps.rs and sent_to_top.rs on a pinned clock
- [ ] Update desktop scroll, ride and native_* tests for full bleed and runway
- [ ] Run both crate suites and fix tests that assumed the end on the bottom
- [ ] Update STYLEGUIDE, desktop-native-chat.md and add the changelog.d entry
- [ ] fmt, clippy -D warnings, tests, check_file_size.sh, then git_ship

<!-- end of generated header: edit below -->

## How it works today

The grid (`aura-ui-terminal`) owns the chat's scroll. It keeps scroll offset in rows from the end, and the desktop paints the same conversation in pixels from an anchor that the grid hands over in `HostedChat`. Three earlier changes shaped the chat's bottom:

- RUS405 added a gap at each end of the chat.
- RUS369 made a sent message come to the top. It does this through a hold in `app/sent_top.rs` (states Waiting, On and Followed) plus a few blank pad rows that shrink as the reply fills them.
- RUS443 turned the bottom gap into a fixed margin that stays at every scroll position. In the grid this is `bottom_margin` and `text_area::above_margin` in `renderer/chat_panel/mod.rs`. On the desktop it is the `floor = rims.bottom - gap` cut in `chat/paint.rs` and `chat/paint/ride.rs::open_area`.

The user wants the fixed margin gone, so the text scrolls right down to the line. The bottom gap should instead be a large runway that is part of the scroll content.

## Decisions

These follow COO2's reading of the request. The user can change them.

- **Full bleed.** The chat's viewport runs down to the line over the input or to-do drawer, in both front ends. Scrolled up, text is cut on the line itself. The top gap, which already scrolls, stays as it is.
- **Runway size.** The content always ends with blank runway rows. Their count is the larger of two values: half the viewport (`height / 2`), or what the latest user message needs to reach the top, which is `height - (content - top of the latest user block's gap)`. Scrolled to the end, there is always a large gap under the text. When the latest exchange is short, the sent message heads the view, as in the screenshot. A full viewport of minimum runway would leave a blank screen at the end, so half is the floor. It is one named constant, so it is easy to change.
- **Sending scrolls to the end.** With that runway, the end of the scroll is exactly "the latest user message at the top". `pin_sent_message` becomes "scroll to the end and follow" (offset 0). The message reaches the top on the frame its block shows, even if it waited for a busy agent.
- **Streaming follows without jumps.** While the reply is shorter than the space under the message, the runway shrinks row for row as the reply grows. The total length stays the same, so the view stays still. Once the reply reaches the half-viewport line, the total grows and following keeps the end there. The switch between the two is continuous, so nothing jumps. A user who has scrolled up stays put, as `sync_chat_scroll` already does.
- **TERMINAL tab unchanged.** It keeps no runway and stays flush to its prompt.
- **Simpler hold state.** The hold and pad machinery (`Hold`, `SentTop`, `chat_held`, `sent_message`, `take_sent_pad`, `drop_sent_hold`, `forget_sent_top`) goes away. So do `HostedChat::held` and `HostedChat::sent`. The desktop finds the latest user block itself, from `BlockRole::User` in the doc.

## Grid side (aura-ui-terminal)

- Replace `app/sent_top.rs` with `app/runway.rs`, keeping `ChatFit`.
  - `chat_runway(fit)` computes the runway rows described above, using `chat_lines.last_user_block()` and `row_of`. It returns 0 in `terminal_mode`.
  - `fit_chat_scroll(fit)` becomes `sync_chat_scroll(content + runway, height, reflowed)` and returns `(total, start)`.
  - `pin_sent_message` calls `scroll_chat_to_bottom` outside terminal mode.
- In `renderer/chat_panel/rows.rs::layout_rows`, compute the runway before `land_chat_jump` and pass it `content + runway`. Otherwise a HISTORY jump would land short by the runway. `blank` stays as total minus content, so `↓ N lines below` still leaves the runway out.
- In `renderer/chat_panel/mod.rs`, delete `bottom_margin`. Draw into the full column and body, so there is no margin and the slid body is the full body. Delete `text_area::above_margin` and its test if nothing else uses it.
- Clean up the rest of the hold code:
  - `scroll.rs`: `scroll_chat_to_bottom` just sets the offset to 0, and `replace_chat_place` stops subtracting the pad.
  - `chat_jump.rs`: drop the `drop_sent_hold` call.
  - `chat_view.rs`: drop the `sent` field.
  - `host_chat.rs`: set `following` to `scroll_offset == 0`, and remove `held` and `sent` from `HostedChat` in `view/chat`.

## Desktop side (aura-desktop)

- `chat/paint.rs`: remove the floor margin, so the chat's open area and the blocks reach `rims.bottom`. Pass the runway in pixels to the scroll: half the body's pixel height, plus the working line's `under`.
- `chat/paint/ride.rs`: drop the `floor` cut from `open_area`. Add a `runway` field to `Scroll`, set by `ride::window`.
- `chat/scroll/mod.rs`:
  - `follow` puts the end at `bottom - runway`, then lifts the blocks so that the latest user block (when placed) and, in a short chat, the first block are no lower than a gap under the top. This replaces `under_sent`.
  - `from_anchor` keeps placing blocks down to the real bottom.
  - The anchored fallback compares against the follow end and no longer checks `held`.
- `working_top` keeps the working line a gap under the last block, clamped to the body's bottom instead of a gap over it.

## Tests

All tests run on a pinned clock (`App::pin_clock`, `hold_loading_waits`, the chat cache's `set_clock`), with no sleeps.

- `app/runway/tests.rs` (unit):
  - The runway is at least half the height.
  - It grows so the latest user block reaches the top, and shrinks as the reply grows while the total stays put.
  - It is 0 in the TERMINAL tab.
  - A jump lands its block at the top with the runway present.
- `renderer/tests/chat_edge_gaps.rs` (rewrite):
  - Scrolled partway, text is inked down to the body's last row: no gap above the line.
  - Scrolled to the end, at least half the body is blank under the last line, and nothing is counted as lines below.
  - The top gap still holds, and the TERMINAL tab stays flush.
- `renderer/tests/sent_to_top.rs` (rewrite): after Enter, from the end and from scrolled up, the sent message is on the body's second row. A streamed reply then fills in under it with the view still. Once it reaches the runway line, the view follows, keeping the end there and moving on by only the rows that ran over.
- Desktop:
  - `chat/scroll/tests.rs`: follow with the runway, and lift to the latest user block.
  - `chat/paint/ride/tests.rs`: no floor.
  - `shell/pointer/tests/native_edges.rs`: the chat is painted down to the line partway, and the runway is blank at the end.
  - `native_follow.rs`, `native_sent.rs`, `native_sent_scroll.rs`: the sent message heads the view, and streaming follows at the runway line.
  - The to-do drawer ride tests: the end sits the runway over the drawer.
- Run the whole `aura-ui-terminal` and `aura-desktop` suites, and fix any other test that assumed the last line sits on the body's bottom.

## Docs and shipping

- Update the edge-gap and sending bullets in `crates/ui/aura-ui-terminal/STYLEGUIDE.md` (around lines 295 and 1250). Add a "Runway at the end" row to the status table in `docs/desktop-native-chat.md`.
- Add the changelog entry `changelog.d/chat-full-bleed-bottom-scroll-sent-messa-rus461.md` with a `##### Changed` section that records the interpretation above.
- Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p aura-ui-terminal`, `cargo test -p aura-desktop` and `bash scripts/check_file_size.sh` from `repos/aura-harness`, then `git_ship`.

## What could go wrong

- Many existing renderer and desktop tests may assume the last line sits on the bottom. Those that do will fail and need their expectations moved to the runway.
- Nearby work by RUS458, RUS459 and RUS460 touches the to-do drawer and chevrons, not the chat body, so conflicts should be small. The merge queue will flag any.
