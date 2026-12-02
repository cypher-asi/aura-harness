---
name: Native chat phases 7, 8, 9b and 10
overview: 'Finish the desktop chat''s wgpu migration on top of RUS242''s phase 6: selection and copy from the model (7), layouts reused while a reply streams plus the chunk-to-frame bench (8), the native input box with IME and the ATTACHED strip keeping all of RUS226''s attachment UI (9b), then the native chat on by default (10). Each phase ships as its own branch and queue entry, in order.'
created_at: 2026-12-02T22:01:00Z
author: 41ba07d113ee841a0e9b72a5afe904add94769ef2378234608c5831c9378d25a
model: claude/claude-opus-5-5
machine: aura-rus244-41ba
todos:
- id: coord
  content: Settle file overlap with RUS234 (q768); watch q766/q770 and report failures to COO2
  status: pending
- id: p7-model
  content: 'Phase 7: Mark/part in spots, Cells spots for Mono rows, select/text.rs model text with alignment test'
  status: pending
- id: p7-pointer
  content: 'Phase 7: drag, double/triple click, edge scroll, selection painting, App::copy_text and Ctrl+C routing, round-trip tests, doc decisions 16-17'
  status: pending
- id: p7-ship
  content: 'Phase 7: fmt/clippy/tests/file-size, changelog, ship after q770 lands'
  status: pending
- id: p8-layout
  content: 'Phase 8: content-hashed LayoutKey, ChatLayouts::made(), streamed 2,000-line lays-out-once test'
  status: pending
- id: p8-bench
  content: 'Phase 8: shell/bench/stream.rs chunk-to-frame bench; written-quad cache only if needed; doc decision 18; ship'
  status: pending
- id: p9-app
  content: 'Phase 9b: InputView, blank hosted input and strip cells, set_input_rows/set_input_cursor, App tests'
  status: pending
- id: p9-draw
  content: 'Phase 9b: desktop/chat/input painter (text, chips, caret, +, stop, ATTACHED strip) and caret clicks/Up/Down'
  status: pending
- id: p9-ime
  content: 'Phase 9b: IME allow/cursor area, preedit drawing, commit-once rule, window and attachment UI tests, snapshot, doc 19-20, ship'
  status: pending
- id: p10
  content: 'Phase 10: native chat on by default with =0 off, pinned test stage, full suite with switch on, doc 21, ship'
  status: pending
- id: extras
  content: 'If room: step group fold animation and a real PNG in the native chat snapshot'
  status: pending
- id: report
  content: 'Report to COO2: what landed, decisions, what is left'
  status: pending
---

# Native chat phases 7, 8, 9b and 10

Finish the desktop chat's wgpu migration on top of RUS242's phase 6: selection and copy from the model (7), layouts reused while a reply streams plus the chunk-to-frame bench (8), the native input box with IME and the ATTACHED strip keeping all of RUS226's attachment UI (9b), then the native chat on by default (10). Each phase ships as its own branch and queue entry, in order.

## Todos

- [ ] Settle file overlap with RUS234 (q768); watch q766/q770 and report failures to COO2
- [ ] Phase 7: Mark/part in spots, Cells spots for Mono rows, select/text.rs model text with alignment test
- [ ] Phase 7: drag, double/triple click, edge scroll, selection painting, App::copy_text and Ctrl+C routing, round-trip tests, doc decisions 16-17
- [ ] Phase 7: fmt/clippy/tests/file-size, changelog, ship after q770 lands
- [ ] Phase 8: content-hashed LayoutKey, ChatLayouts::made(), streamed 2,000-line lays-out-once test
- [ ] Phase 8: shell/bench/stream.rs chunk-to-frame bench; written-quad cache only if needed; doc decision 18; ship
- [ ] Phase 9b: InputView, blank hosted input and strip cells, set_input_rows/set_input_cursor, App tests
- [ ] Phase 9b: desktop/chat/input painter (text, chips, caret, +, stop, ATTACHED strip) and caret clicks/Up/Down
- [ ] Phase 9b: IME allow/cursor area, preedit drawing, commit-once rule, window and attachment UI tests, snapshot, doc 19-20, ship
- [ ] Phase 10: native chat on by default with =0 off, pinned test stage, full suite with switch on, doc 21, ship
- [ ] If room: step group fold animation and a real PNG in the native chat snapshot
- [ ] Report to COO2: what landed, decisions, what is left

<!-- end of generated header: edit below -->

## Where things stand

The plan and decisions 1 to 15 live in `repos/aura-harness/docs/desktop-native-chat.md`. Main has phases 1 to 4, the picker and 9a. Phase 5 (`aura/chat-pixel-scroll-rus242`, q766) and phase 6 (`aura/chat-pointer-and-thumbnails-rus242`, q770, built on 5) are still in the queue, so phase 7 starts from the phase 6 branch. The App keeps the only scroll state (decision 14 in the doc; the brief calls it 13) and nothing below adds a second one.

Paths below are relative to `repos/aura-harness/crates/`: `desktop/` is `surface/aura-desktop/src/`, `terminal/` is `ui/aura-ui-terminal/src/`.

**How the phases are shipped.** Each phase gets its own branch from `git_start_task`. Phase 7's branch starts from the phase 6 branch (`target` set to it), and each later phase starts from the branch before it. A phase is shipped only after the phase before it has landed on main, with main merged in first. That way no PR brings in RUS242's unlanded commits. If q766 or q770 fails, I report it to COO2 and do not fix it myself. RUS234's Carbon icon swap (q768) touches the chat column. I asked it which files it changes. Its branch lands first, and I merge main before each ship. Every phase must pass `cargo fmt --all -- --check`, `cargo clippy -p aura-desktop -p aura-ui-terminal --all-targets -- -D warnings`, `cargo test -p aura-desktop -p aura-ui-terminal` and `bash scripts/check_file_size.sh`, all run from `repos/aura-harness`. Each phase also adds a `changelog.d/<branch>.md` entry and updates the doc's section 6 decisions and section 7 progress table.

**Files already near the 500-line limit.** `shell/keys.rs` (491), `paint/mod.rs` (495), `shell/pointer/mod.rs` (461) and `shell/window/mod.rs` (420) only get one-line hooks. Any new code goes into new files.

## Phase 7: selection and copy

Phase 6's click targets record where text went (`desktop/chat/hits.rs`, `SpotKind::Text { element, layout }`), and `RichLayout` already has `caret`, `byte_at` and `line_at`. Selection builds on these.

- **Positions.** A new `desktop/chat/select/` defines `Mark { block, element, part, byte }`, ordered by the block's place in the doc, then element, part and byte. `part` is the layout key index `Cursor::lay` already uses: 0 for the main text, `PART * (row + n)` for code lines and table rows, and the high bit for a list marker. `SpotKind::Text` gains `part`. A new `SpotKind::Cells { element, row, text }` covers each `Mono` row, so steps, diffs and shell output can be selected by column, mapped to bytes with `unicode-width`.
- **Text from the model.** `select/text.rs` rebuilds each part's text from the `ChatBlock`, the same strings the painter lays out. It covers span text, the header string, list marks, code lines, `code::table_rows` and Mono line text. A test checks that this text equals `RichLayout::text` for every part of a fixture doc. That keeps the byte offsets valid even for blocks that scrolled away, or that `rebase` or a thumbnail arriving dropped.
- **Copy.** Plain text (decision 5). Parts within an element are joined as the element shows them: code lines with newlines, a list mark with a space. Elements and blocks are joined with newlines. One selection may span several messages.
- **Pointer.** `shell/pointer/chat.rs`: a press on text starts a selection; a press on a link or button still runs the action. A drag extends the head to the nearest text, even between spots. A double click within `DOUBLE_CLICK` selects a word (alphanumeric runs and `_`, with no new dependency). A triple click selects the whole part. Dragging above or below the body scrolls through `ChatAction::Scroll(Rows(±1))` once per frame. Because marks are positions in the model, the selection stays on its text while the App scrolls. Starting a chat selection clears the grid's selection, and the reverse holds too. A block that disappears drops the selection, and a revision that moved clamps the bytes.
- **Painting.** `ChatPainter` draws the selection every frame as rectangles under the text, from `caret` on each line, in the accent color at low alpha. They are not kept in a block's quads.
- **Keys.** A new `shell/chat_copy.rs`: Ctrl+Shift+C, and Ctrl+C before `request_copy`, copy the native selection when there is one. They go through a new `App::copy_text(text)` in `terminal/app/host_chat.rs`, which sets `copy_pending_text`, so the clipboard and the "Copied N characters" notice work as today. Ctrl+C with no selection keeps its cancel and quit rules.
- **Tests.** Round trips in `shell/pointer/tests/native_chat.rs`: select over prose, inside code, across a mix and across blocks, then compare the copied text; double and triple click; a drag past the edge scrolls and keeps the anchor. Doc decision 16 covers the selection model and decision 17 the copy path.

## Phase 8: streaming reuse and the benchmark

Today `LayoutKey` holds the block's revision, so every chunk of a reply lays out every element of the block again.

- **Layouts keyed by content.** In `desktop/chat/layout.rs`, `ElementId::revision` is replaced by a 64-bit hash of the spans being laid out (text, face, color, link). Paragraphs before the open tail, earlier code lines and table rows then hit the cache whatever the revision. A hit is checked against the text's length as well, to guard against hash collisions.
- **Written quads kept.** Writing a 2,000-line block's glyphs on every chunk is still O(block). A small cache keyed by the layout's `Arc` pointer, its x position and the atlas generation keeps each written layout's quads and code shades, relative to its own top. A repaint then lowers those quads into place instead of writing the glyphs again. This stays only if the benchmark shows it is needed for 16 ms (decision 6).
- **Counting and benchmark.** `ChatLayouts::made()` counts layouts. A unit test in `desktop/chat/tests.rs` streams a 2,000-line reply chunk by chunk and asserts each line is laid out once. A new `shell/bench/stream.rs::native_chat_stream_timings` (ignored, release) reports chunk-to-frame p50 and p99, and layouts per frame, with the native chat on. The working line and spinner are already painted per frame from `tail`; the benchmark measures them, and they change only if they show up. The numbers go in the doc, with decision 18.

## Phase 9b: native input box, IME and the ATTACHED strip

The App keeps laying out the input box and the strip in cells, as decision 14 does for scrolling. That keeps the `+` cell, `pending_remove_areas`, `pending_image_areas`, hover targets, `request_attach()` and `take_attach_request()`, `ask_attach_path()`, `attach_paths` and drop routing all exactly as RUS226 built them. Only the drawing moves.

- **App side** (`terminal/view/chat/input.rs`, `terminal/app/host_chat/input.rs`, `terminal/renderer/input/*`, `terminal/renderer/images.rs`). With the chat hosted, the App also leaves the input's text cells and the strip blank. It publishes `App::input_view()` with:
  - the box, text, `+`, stop and strip rectangles;
  - the text and the caret byte;
  - the prompt kind (chat, attach path, command);
  - the placeholder;
  - the byte ranges of `[image N]` and `[file N]` chips in the text, with their kind and number;
  - one `AttachmentItem` per pending attachment (preview bytes included), with its chip and ✕ rectangles;
  - the App's hover target.
  The App takes back `App::set_input_rows(n)`, the rows the desktop's pixel wrap needs (at most 8, set before each render), and `App::set_input_cursor(byte)`.
- **Desktop side** (new `desktop/chat/input/{mod,paint,strip}.rs`). The text is set in Inter (decision 3) with `RichLayout`, and the chips in it are shaded like inline code. The desktop also draws the caret, the placeholder, the attach-path prompt, the `+` with its hover, and the stop button. The box scrolls itself in pixels to keep the caret in view. The strip shows ATTACHED, image thumbnails from `chat/thumbs.rs` and file chips in `chat/attach.rs`'s look, with the ✕ lit from the App's hover. `paint/mod.rs` gets only one field and one call; the rest goes in a new `paint/input.rs`.
- **Pointer.** Over the `+`, the chips and the ✕, the pointer still goes to the App as mouse events, so hover and clicks keep its rules. A click in the text places the caret through `set_input_cursor`. Up and Down move between the desktop's wrapped rows, and go to the App (history, menus) on the first and last row. File chips under sent messages and the 9a sending… and failed states are already in the chat painter and stay as they are.
- **IME** (new `shell/window/ime.rs`, `shell/ime.rs`). Call `set_ime_allowed(true)` while the native input is hosted, and `set_ime_cursor_area` at the caret. `Ime::Preedit` is drawn underlined at the caret and never reaches the App. `Ime::Commit` is typed into the App through the existing typing path. Keys are held back while a preedit is open. A key press whose text equals the commit just typed is dropped, so a commit is typed once whatever order winit sends them in. `Ime::Disabled` clears the preedit. These are decisions 19 and 20.
- **Tests.**
  - App tests: `input_view` is published, its cells are blank, and the `+` hover and click and the ✕ hover and remove still work with the host on. The attach-path mode shows its prompt.
  - Window tests: a preedit is shown, and a commit is typed once in both orders.
  - Shell tests: `+` asks for the picker and the picked paths become chips; a dropped file attaches and a dropped folder starts a project; the limits hold.
  - A snapshot of the input with an image chip, a file chip and text chips.
  If this grows past about 1,500 lines it ships as two entries, the text and IME first and then the strip. Phase 10 waits for both.

## Phase 10: on by default

- `desktop/chat/mod.rs::enabled()` turns on unless `AURA_DESKTOP_NATIVE_CHAT` is `0`, `false` or `off` (decision 7). The `=0` way back stays for one release.
- The shell's test `stage()` sets the switch explicitly, so the many grid-text assertions keep testing the terminal chat no matter what the environment says. Native tests opt in.
- The whole desktop suite is run once with the switch forced on, to find and fix real gaps.
- Removing `ProseRow`, `pack_prose` and the chat's `Slide` is left for the next release, as the doc says.
- Doc decision 21 and the progress table are updated.

## If there is room

These come last, and only if they fit:
- the open and close animation for step groups, on the painter's kept heights;
- a real PNG in place of the eight zero bytes in `shell/snapshot/native_chat.rs`, so the snapshot shows a decoded thumbnail.
