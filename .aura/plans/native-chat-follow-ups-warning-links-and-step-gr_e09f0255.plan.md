---
name: 'Native chat follow-ups: warning links and step-group fold'
overview: Make URLs in warnings clickable in the native chat in every case (today they are only when the warning stands alone), and build the step-group open/close animation the grid chat has, sharing its timing, without touching phase 8's layout reuse or the streaming path.
created_at: 2026-12-02T23:06:40Z
author: 1ca9385d2bb9ca65564655c37365e4cce6f6adf554b54b1e95dceaa9a1f1754e
model: claude/claude-opus-5-5
machine: aura-rus250-1ca9
todos:
- id: branch
  content: git_start_task; merge origin/aura/native-chat-on-by-default-rus244 if q782 is not on main
  status: pending
- id: warn-tests
  content: Write warning-link tests (doc builder, App host_chat, native pointer) and confirm the notice-run cases fail
  status: pending
- id: notice-runs
  content: Build notice runs as one System block with Notice/Error elements and running link numbers
  status: pending
- id: share-timing
  content: Move TURN and eased to paint/fold.rs and use them from shell/pointer/turn.rs
  status: pending
- id: fold-module
  content: 'Add chat/fold.rs: Folds request/start/height/draw/active/clear with chevron through Pen::mono'
  status: pending
- id: wire-fold
  content: Wire folds into ChatPainter (now on ChatCanvas, draw_placed helper), Painter::chat_mut, press_chat and frame dirty
  status: pending
- id: fold-tests
  content: Unit tests in chat/fold.rs and the stage test for opening and closing over the turn
  status: pending
- id: docs
  content: Doc decisions 22 and 23, progress rows, changelog.d entry
  status: pending
- id: checks
  content: fmt, clippy -D warnings, aura-desktop and aura-ui-terminal tests, file-size check, stream timings bench
  status: pending
- id: ship
  content: git_ship and report to COO2
  status: pending
---

# Native chat follow-ups: warning links and step-group fold

Make URLs in warnings clickable in the native chat in every case (today they are only when the warning stands alone), and build the step-group open/close animation the grid chat has, sharing its timing, without touching phase 8's layout reuse or the streaming path.

## Todos

- [ ] git_start_task; merge origin/aura/native-chat-on-by-default-rus244 if q782 is not on main
- [ ] Write warning-link tests (doc builder, App host_chat, native pointer) and confirm the notice-run cases fail
- [ ] Build notice runs as one System block with Notice/Error elements and running link numbers
- [ ] Move TURN and eased to paint/fold.rs and use them from shell/pointer/turn.rs
- [ ] Add chat/fold.rs: Folds request/start/height/draw/active/clear with chevron through Pen::mono
- [ ] Wire folds into ChatPainter (now on ChatCanvas, draw_placed helper), Painter::chat_mut, press_chat and frame dirty
- [ ] Unit tests in chat/fold.rs and the stage test for opening and closing over the turn
- [ ] Doc decisions 22 and 23, progress rows, changelog.d entry
- [ ] fmt, clippy -D warnings, aura-desktop and aura-ui-terminal tests, file-size check, stream timings bench
- [ ] git_ship and report to COO2

<!-- end of generated header: edit below -->

## Where things stand

q782 (phase 10, `aura/native-chat-on-by-default-rus244`) has not landed on main yet. The build starts with `git_start_task`, then merges `origin/aura/native-chat-on-by-default-rus244` into the new branch if main still lacks it. That way the doc's decision 21 and the test stage's `native_chat: false` pin are there. `git_ship` pulls main again before the merge queue takes the branch.

## Gap 1: links in warnings

**What I found.** `UiCommand::ShowWarning` adds a one-line System message (`warning: …`). The doc builder (`aura-ui-terminal/src/renderer/chat_lines/doc/mod.rs`) turns a one-member System block into `Element::Notice` spans with `plain_linked`, so its URL carries a link. The native painter (`chat/block.rs::marked`) keeps that link on the rich span, so **a warning on its own is clickable**.

The gap is elsewhere. `block_runs` (`chat_lines/timeline.rs`) puts consecutive notices into one block, and that covers warnings, errors, successes and `policy:` lines alike. `role_of` makes any block with more than one member `BlockRole::Rows`, and that becomes a single `Element::Mono` of cells. Cells carry no links, so **a warning that follows another notice has a dead URL** in the native chat. The block's first row also gets a Toggle spot, so a click there tries to fold a notice. The grid chat lays out every notice with `linked_prefixed_lines`, so its links work in both cases.

**Fix.** In `doc/mod.rs`, `role_of` returns `BlockRole::System` when every member `is_notice` (reached through `super::timeline::is_notice`). `notice` becomes `notice_into(&mut DocText, content, theme)`, and `body` calls it once per member into one `DocText`. Link numbers then run on across the members, because `DocText::spans` offsets by the links already held. An error member still becomes `Element::Error`. The painter needs no change: it already paints `Notice` and `Error` as rich text with links, and selection text already handles them.

**Tests, written first so they fail before the fix:**
- `doc/tests.rs`: a line cache with a success, then a warning with a URL, then an error with a URL builds one System block. Its outline is two notices and one error, and both URLs are in `links` with the right span indices.
- `app/host_chat/tests.rs`: `ShowSuccess`, then `ShowWarning("rate limited, see https://example.com/limits")`, hosted and drawn. `ChatAction::OpenLink` on the System block's link opens exactly that URL (`opened_links`).
- `aura-desktop/src/shell/pointer/tests/native_chat.rs`: `a_url_in_a_warning_is_a_link_alone_or_after_another_notice`. It runs for a lone warning (which passes today) and for a success followed by the warning (which fails today). The pointer over the URL gives `ChatHit::Link`, the hand cursor, and a block link equal to the URL. The words before it are `Text` with the text cursor. The test does not click, because outside aura-ui-terminal's own tests a click starts the system opener.

## Gap 2: the step-group fold

**How the grid does it.** On a click that flips `▸`/`▾`, `shell/pointer/turn.rs` turns the chevron over `TURN` (150 ms), easing out cubically (`eased`). `paint/fold.rs` moves the rows both frames share from their old place to the new one. Rows coming in are cut to the gap as it opens, and rows going are kept from the frame before and cut to the gap as it closes. Folds done with keys switch at once.

The native chat skips all of this. `press_chat` sends `ChatAction::ToggleGroup`, the block's revision moves, and the painter repaints it at its new height at once.

**Shared timing.** `TURN` and `eased` move from `shell/pointer/turn.rs` to `paint/fold.rs` as `pub(crate)` and are re-exported from `paint/mod.rs`. `turn.rs` imports them from there, so both chats open in the same time and curve.

**New `chat/fold.rs`.** This module owns the native fold:
- `Folds { pending: Option<u64>, running: Option<Folding> }`. A `Folding` holds the block id, `started`, the block's layers as painted before the click (`before: Layers`), the height it starts from, the chevron's degrees from and to, and the arrow's column and style in the block's first Mono row.
- `request(block)` is called on a Toggle click. `start(blocks, doc, now)` is called at the top of `ChatPainter::paint`. If the pending block's kept revision differs from the doc's, it takes the old `Painted` out of the kept map, which forces the repaint anyway, and starts a `Folding` at `now`. If the revision did not move, it drops the request.
- A fold that starts while another runs on the same block starts from the height and degrees shown at that moment, as the grid's chevron does.
- `height(id, painted, now)` gives the eased height between the start height and the new one.
- `draw(id, painted, top, now, pen, out)` draws three things:
  - The new layers cut to the eased height, leaving out the quads whose centre is in the arrow's cell.
  - While closing, the old layers cut between the new height and the eased height, so rows going are cut to the closing gap.
  - The chevron at its eased angle, as one row through `Pen::mono`: blank cells up to the arrow's column, then `shapes::chevron(degrees)` in the arrow's style, through the grid brush.
- `active(now)` is true while a fold is pending or under `TURN`. `clear()` drops a running fold whose quads point into an atlas that changed.

**Wiring:**
- `ChatCanvas` gains `now: Instant`. It is set in `shell/refresh.rs::chat_of` from `paint_frame`'s `now`, and in the two `ChatCanvas` literals in `chat/tests.rs`.
- In `chat/paint.rs`, `ChatPainter` holds `folds`. `paint` calls `folds.start`, and the `place` closure returns `folds.height(...)`. The placing loop moves into a helper (`draw_placed`), which sends the folding block through `folds.draw`, so `paint` stays under clippy's 50 lines. `tail_top` uses the folded height. `clear` and `rebase` also clear the folds. The file stays under 500 lines (431 today).
- `paint/mod.rs` gains `Painter::chat_mut()`.
- In `shell/pointer/chat.rs::press_chat`, a `ChatAction::ToggleGroup { block }` also calls `self.painter.chat_mut().fold(block)`.
- In `shell/mod.rs::frame`, `dirty` also ORs `self.painter.chat().folding(now)`, so frames keep coming for the 150 ms as they do for `pointer.turning.active()`.

**Why streaming and phase 8 are safe.** Layouts are still cached by content, and nothing is laid out again for a fold. The fold is only live for 150 ms after a click. On every other frame the extra cost is a check that an `Option` is `None`. The kept-block path (`painted`) is unchanged.

**Tests:**
- Unit tests in `chat/fold.rs` on hand-made `Layers`:
  - Opening halfway shows only the rows above the eased height.
  - Closing keeps the old rows between the new height and the eased height.
  - The arrow cell's quads are left out of the new layers.
  - Height and degrees ease from start to end and stay at the end.
  - A fold restarted midway begins where the first one was.
- A stage test in `native_chat.rs`, `a_group_of_steps_folds_open_and_shut_over_the_turn`:
  - Add two finished steps and click the toggle at `stage.now`.
  - Drawing at 0, 50 and 150 ms, the group's top (the last block, sitting on the end) moves strictly between its closed and open places, then lands where an unanimated paint puts it.
  - `stage.shell.dirty()` is true midway and false after.
  - Clicking again closes it the same way.
- The existing `a_group_of_steps_opens_and_closes_from_its_row`, `a_streamed_reply_lays_out_each_line_once` and the grid's `chat_folds` tests must still pass.

## Docs, changelog and checks

`docs/desktop-native-chat.md` gets two new decisions:
- **22.** A run of notices is one System block of `Notice`/`Error` elements, so their links work.
- **23.** The native fold: shared `TURN`/`eased`, the old block kept and cut to the closing gap, the chevron through `Pen::mono`, clicks only.

The progress table changes too:
- Phase 6's row says the fold animation is built.
- Phase 10's "still to come" keeps only removing the prose path.
- A new row covers these follow-ups.

The changelog entry goes in `repos/aura-harness/changelog.d/native-chat-follow-ups-warning-links-ste-rus250.md`, with a Fixed item for the links and a Changed item for the animation.

Run from `repos/aura-harness`:
- `cargo fmt --all`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-desktop`
- `cargo test -p aura-ui-terminal`
- `bash scripts/check_file_size.sh`
- `cargo test --release -p aura-desktop -- --ignored --nocapture native_chat_stream_timings`, to confirm the 2,000-line p99 stays near 9.5 ms and under 16 ms. The numbers go in the report.

Then `git_ship`.
