---
name: Native chat phases 5 to 10
overview: Land RUS233's queued phase 4 and early phase 9 entries, then build and ship the remaining phases of `docs/desktop-native-chat.md` (5 to 10) one merge-queue entry each, ending with the native chat on by default on the desktop and `AURA_DESKTOP_NATIVE_CHAT=0` as the opt-out.
created_at: 2026-12-02T20:53:33Z
author: 4115fd3a7272842c3f69f8496a593457bfdb6fe6ef3db6cf2323132ddc2503ed
model: claude/claude-opus-5-5
machine: aura-rus242-4115
todos:
- id: land-queued
  content: Watch q745 and q744; fix, merge main and requeue either if it fails
  status: pending
- id: p9a-upload-state
  content: 'Phase 9a: UploadState, AttachmentsStored/Failed from aura-app, chip state, ✕ hover, RUS226 UI audit; ship'
  status: pending
- id: p5-scroll
  content: 'Phase 5: desktop pixel scroll, height index, native scrollbar, jumps and flash, page keys, set_chat_window, bench; ship'
  status: pending
- id: p6-pointer
  content: 'Phase 6: native hits, hover, copy buttons, toggles with fold, thumbnails via image crate into atlas; ship'
  status: pending
- id: p7-select
  content: 'Phase 7: native selection (drag, double, triple, autoscroll) and copy from the model; ship'
  status: pending
- id: p8-stream
  content: 'Phase 8: element layouts cached by content, tail-only relayout, motion retouch, chunk bench; ship'
  status: pending
- id: p9b-input
  content: 'Phase 9b: InputView, native input box with chips and + in Inter, IME preedit and commit, drops on panel; ship'
  status: pending
- id: p10-cutover
  content: 'Phase 10: native chat on by default with =0 opt-out, docs and snapshots; ship'
  status: pending
- id: report
  content: 'Report to COO2: what landed, decisions, anything left'
  status: pending
---

# Native chat phases 5 to 10

Land RUS233's queued phase 4 and early phase 9 entries, then build and ship the remaining phases of `docs/desktop-native-chat.md` (5 to 10) one merge-queue entry each, ending with the native chat on by default on the desktop and `AURA_DESKTOP_NATIVE_CHAT=0` as the opt-out.

## Todos

- [ ] Watch q745 and q744; fix, merge main and requeue either if it fails
- [ ] Phase 9a: UploadState, AttachmentsStored/Failed from aura-app, chip state, ✕ hover, RUS226 UI audit; ship
- [ ] Phase 5: desktop pixel scroll, height index, native scrollbar, jumps and flash, page keys, set_chat_window, bench; ship
- [ ] Phase 6: native hits, hover, copy buttons, toggles with fold, thumbnails via image crate into atlas; ship
- [ ] Phase 7: native selection (drag, double, triple, autoscroll) and copy from the model; ship
- [ ] Phase 8: element layouts cached by content, tail-only relayout, motion retouch, chunk bench; ship
- [ ] Phase 9b: InputView, native input box with chips and + in Inter, IME preedit and commit, drops on panel; ship
- [ ] Phase 10: native chat on by default with =0 opt-out, docs and snapshots; ship
- [ ] Report to COO2: what landed, decisions, anything left

<!-- end of generated header: edit below -->

## Where things stand

`repos/aura-harness/docs/desktop-native-chat.md` is the approved plan. Phases 3, 1 and 2 are on main: `ChatDoc` and `HostedChat` (`terminal/view/chat/`), `App::set_host_chat`, `chat_view`, `chat_clip` and `chat_action` (`terminal/app/host_chat.rs`), and rich text layout in pixels (`desktop/text/rich/`, `desktop/chat/layout.rs`). Two entries from RUS233 are queued and not merged yet: q745 `aura/chat-native-paint-rus233` (phase 4: `desktop/chat/{block,code,look,attach,paint}.rs`, painting from the grid's anchor) and q744 `aura/upload-picker-chip-state-rus233` (rfd picker as `Effect::PickFiles`). Neither has a PR open yet, so both are still waiting their turn. Paths below are relative to `repos/aura-harness/crates/`; `desktop/` is `surface/aura-desktop/src/` and `terminal/` is `ui/aura-ui-terminal/src/`.

Today the hosted chat still scrolls by the App's grid rows (`HostedChat::anchor` holds a block and grid rows), the pointer still reaches the App as crossterm cell events, copy reads blank cells, and the input box, the `+` cell, the ATTACHED strip and its ✕ buttons are grid cells. An upload that fails only sends `UiCommand::ShowWarning` from `surface/aura-app/src/event_loop/uploads/mod.rs::stage`. Nothing tells the App that an upload was stored.

## How the work is run

The phases share files (`shell/pointer/*`, `shell/keys.rs`, `desktop/chat/*`) and one git working tree, so they are built one after another. Each phase gets its own branch from `git_start_task`, its own changelog entry in `repos/aura-harness/changelog.d/<branch tail>.md`, a row in the doc's progress table (section 7), any new decision in section 6, and its own `git_ship`. If the phase before has not merged yet when the next one starts, the new branch merges that branch in, so the queue lands them in order. Main is merged in before each ship, as RUS237, RUS235 and RUS236 are landing in `aura-ui-terminal` at the same time.

Before each ship, run these from `repos/aura-harness`:

- `cargo fmt --all -- --check`
- `cargo clippy -p aura-desktop -p aura-ui-terminal --all-targets -- -D warnings`, adding `-p aura-ui -p aura-app` when they changed
- `cargo test -p aura-desktop -p aura-ui-terminal`, plus the other crates that changed
- `bash scripts/check_file_size.sh`, which allows 500 lines per file
- `cargo hakari generate && cargo hakari manage-deps` after any dependency change

`shell/pointer/mod.rs` (487 lines), `shell/keys.rs` (491) and `shell/mod.rs` (456) are near the limit, so new pointer, key and IME code goes into new files such as `shell/pointer/chat.rs` and `shell/ime.rs`.

## Step 0: Land q745 and q744

Check the queue with `gh pr list --state all --head <branch>` and follow the queue's messages. If either entry fails, check out its branch, merge main, fix it, rerun the checks above and ship it again with `git_ship`. They overlap only in `shell/refresh.rs` and the doc. Whichever lands second takes main in and resolves the conflict. Phase 5 builds on phase 4, so the upload-state work (phase 9a) goes first while q745 waits.

## Phase 9a: Upload state on chips, ✕ hover, and checking the attachment UI

This part is App-side only and doesn't need phase 4, so it ships first.

- **Upload state.** Add `UploadState { Pending, Stored, Failed(String) }` to `ui/aura-ui/src/events/views/attachments.rs` as a `#[serde(skip)]` field on `AttachmentView`. It defaults to `Stored`, so messages reloaded from history never show as pending. `sent_views` (`terminal/app/images/mod.rs`) sets it to `Pending`.
- **The new messages.** Add `UiCommand::AttachmentsStored { agent_id, views }` and `UiCommand::AttachmentsFailed { agent_id, names, reason }`. `uploads::stage` sends them after `stage_in`. The warning note stays alongside the failure message.
- **Matching a message.** The App applies each message to the oldest user message for that agent that still has `Pending` attachments, matching by `(kind, label, name)`. It fills in `upload_id` and `workspace_path`, or sets `Failed`. This is safe because the event loop stages each agent's messages in order. The channel chat path (`event_loop/channels/chat/`) gets the same treatment.
- **Showing it.** `AttachmentItem` (`view/chat/attach.rs`) carries the state, so `ChatDoc` shows it. In the terminal, a sent message's file caption gains ` · sending…` or ` · failed`.
- **✕ hover.** Add `HoverTarget::RemoveAttachment(kind, label)` from `pending_remove_areas` in `app/mouse.rs`. `renderer/images.rs` highlights the button under the pointer, as `renderer/input/draw.rs` does for the `+`.
- **Checking RUS226's UI.** Confirm each part of the attachment UI still works: the `+` cell with its hover and `request_attach`, the ATTACHED strip, chips with ✕ remove, drop routing (`shell/pointer/mod.rs::path_dropped`), and keying by `(upload_id, name)`. Each gets a test if it has none.
- **Tests.** Add App tests for stored, failed, the matching order and the hover, and an aura-app test that `stage` sends both messages.

## Phase 5: Pixel scrolling

**Decision:** while it hosts the chat, the desktop owns the scroll.

- **The scroll and the index.** New `desktop/chat/scroll.rs` keeps an anchor (a block id and the pixels into it) and whether the view follows the end. New `desktop/chat/index.rs` keeps every block's height as a prefix sum. Blocks not laid out yet get an estimate from their text length, and an estimate is corrected without moving what is on screen. `paint.rs::place` places blocks from this scroll instead of `HostedChat::anchor`.
- **Wheel and touchpad.** Over the chat body they move the native scroll by pixels with `glide`'s easing constants, in new `shell/pointer/chat.rs`, instead of sending crossterm scroll rows. The chat's row `Slide` is not used while hosted.
- **Keys and jumps.** The App keeps the keys. While hosted, page keys, Home and End, and HISTORY jumps (`app/chat_jump.rs`) are queued as `ChatScrollRequest`s plus a new `JumpTo { block, flash }` and handed over by `App::take_chat_requests()`. The desktop eases to the target and paints the flash fading over the target block.
- **Reporting back.** The desktop reports `App::set_chat_window(first_block, last_block, following, pixels_below)`. The App's following and unread logic and the lines-below count use it, with lines being pixels divided by the line height.
- **Chrome.** The grid's scrollbar and lines-below row are left blank while hosted. The desktop paints its own scrollbar, thin and rounded, which can be dragged and clicked on its track, plus the lines-below pill.
- **Tests.** A jump lands on its block. A streaming reply keeps the view still unless it is at the bottom, and follows it there. The estimate correction doesn't move the screen. `shell/bench/scroll.rs` gets a hosted variant with a swarm streaming, measured against the doc's target of 60 fps with frame p99 at most 8 ms.

## Phase 6: Pointer clicks and real thumbnails

- **Hits.** Painting records each placed element's rectangle and layout. New `desktop/chat/hits.rs` maps the pointer to a link (`RichLayout::link_at`), a code copy button, a group or step toggle (`Mono` rows with a toggle, the header), or an attachment. Clicks go to `App::chat_action`; hover sets the hand cursor and lights the copy button and links. Over the body, the pointer no longer sends crossterm events, but the grid's overlays (menus) inside `chat_clip`'s holes still get them.
- **Fold animation.** A group toggle eases the block's height open or shut using `paint/fold.rs`'s timing.
- **Thumbnails.** Add `image = { workspace = true }` to aura-desktop; the workspace already uses it, so only hakari changes. New `desktop/chat/thumbs.rs` decodes and scales on a worker thread, keyed by `AttachmentKey` and size. Results are put in the glyph atlas as RGBA slots (`Fill::Image`, as color glyphs are), under a memory cap with LRU eviction, and only for blocks near the screen. The placeholder keeps the final size, so nothing jumps when the image arrives. **Decision:** use the existing atlas rather than a second texture, which keeps the one instanced draw. Record this in the doc.
- **Tests.** Pointer tests for every hit kind, attachments included (an image opens the viewer, a file reveals its folder). An image snapshot. The thumbnail cache stays within its cap.

## Phase 7: Selection and copy

- **Selecting.** New `desktop/chat/select.rs` holds a selection between two positions (block, element, byte) from `RichLayout::byte_at`. `Mono` rows are positioned by row and column. Selections are drawn as rectangles under the text. Drag selects, a double click takes a word, a triple click takes an element, and dragging past the body's edge scrolls while it selects.
- **Copying.** Copy builds plain text from the model: elements joined by newlines, blank lines between blocks, and code and table text as written. A selection can span messages. While a native selection exists, Ctrl+C or Ctrl+Shift+C goes to new `App::copy_text(text)`, which reuses `copy_pending_text` so the copy notice is the same. This is in a new key file, since `shell/keys.rs` is full. It fixes phase 2's note that the grid's copy read blank cells while hosted.
- **Tests.** Round trips over prose, code, a mix, and across blocks, comparing the copied text; plus selecting while scrolling.

## Phase 8: Streaming speed

- **Caching.** Today a changed revision lays the whole block out again. `ChatLayouts` and the painter will key element layouts by the element's content hash instead of the block revision, so settled elements are reused and only the open tail is laid out. The painter rebuilds a block's quads from cached element pieces.
- **Retouching.** The working line and the spinner rows are retouched in place through `paint/motion.rs` without repainting the blocks.
- **Bench.** `shell/bench/` gets chunk-to-frame time. The targets are a chunk on screen within 16 ms and no full relayout per chunk.
- **Tests.** A streamed 2,000-line block lays out each line once.

## Phase 9b: Native input box, IME and the native attachment UI

- **InputView.** New `terminal/view/input.rs` holds `InputView`: text, cursor, selection, placeholder, the `+` and its hover, the chips (kind, name, size, label, thumbnail key, upload state, ✕ hover), and the stop button. `App::input_view()` publishes it while hosted, and the grid leaves the input box blank and skipped.
- **Drawing.** New `desktop/chat/input.rs` draws it in Inter, decision 3's proportional face, through `desktop/chat/attach.rs` so the chips share one look with the sent attachments. That covers the `+` at the far left, the chips row with thumbnails or file icons and the ✕ hover, the wrapped text, the cursor and the stop button.
- **Actions.** Clicks become `App::input_action` (`RequestAttach`, `RemoveAttachment`, `OpenChip`, `SetCursor`, `Stop`). Keys still edit through the App. Up and Down move by the desktop's pixel layout and are sent as `SetCursor`.
- **Sizing.** The desktop reports the rows its wrapping needs (`App::set_input_rows`), so the App sizes the box.
- **IME.** New `shell/ime.rs` turns on `Window::set_ime_allowed(true)`. Preedit text is drawn underlined at the cursor. A commit is typed once (`App::insert_typed`), and `set_ime_cursor_area` follows the cursor.
- **Drops.** A file dropped anywhere on the chat panel is attached (decision 9).
- **Tests.** Preedit shows and a commit types once. The `+` asks for a picker, and the paths it returns become chips. ✕ removes the attachment. The terminal's limits still hold. Input snapshots with chips in each upload state.

## Phase 10: On by default

- `desktop/chat/mod.rs::enabled` returns true unless `AURA_DESKTOP_NATIVE_CHAT` is `0`, `false` or `off`.
- Update `docs/configuration.md` and the doc, decision 7 and section 7.
- Update the snapshots once.
- The removal of `ProseRow`, `pack_prose` and the chat's `Slide` waits one release, as the doc says. Phase 11 stays deferred.

## What could go wrong

- **Conflicts.** Merges with RUS237's app shell, RUS235's channel groups and RUS236's theming in `aura-ui-terminal`, and in `ChatColors` for theming. Merge main often.
- **Estimated heights.** They can make the scrollbar shift a little. This is accepted by the doc's section 5.
- **Atlas pressure.** Thumbnails add to it; a cap and LRU bound it, and `Atlas::set_limit` can be raised.
- **IME testing.** It is platform-specific, so tests drive winit `Ime` events directly.
- **Only real blockers go to COO2.** Everything else is decided with the doc's recommendation and recorded in section 6.
