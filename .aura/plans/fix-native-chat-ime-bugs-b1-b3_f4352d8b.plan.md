---
name: Fix native chat IME bugs B1-B3
overview: Fix the three IME bugs RUS268's real-IME run found in the native chat input. B1 is ibus cancel on X11, B2 is X11 candidate windows over the text row, B3 is a long composition not wrapping. Each fix gets a regression test, then RUS268's harness is re-run on X11 and sway and its findings doc is updated.
created_at: 2026-12-03T07:42:08Z
author: 8072aad467b61f567313cedb7b38e93076b60fde0d0ade63eedb9b849ed8af5f
model: claude/claude-opus-5-5
machine: aura-rus284-8072
todos:
- id: branch
  content: git_start_task, merge origin/aura/real-ime-check-native-chat-rus268
  status: pending
- id: b1-commit
  content: 'B1: control-character commits act as Enter/Tab/Backspace/Delete/Escape in Shell::ime_commit'
  status: pending
- id: b1-escape
  content: 'B1: X11 raw Escape -> CANCEL_GRACE deadline clears a stale preedit (device_event, ime::raw_key, pacing)'
  status: pending
- id: b3-app
  content: 'B3: App::set_input_composing, composing spliced into shape(), InputRow.composing per row'
  status: pending
- id: b3-desktop
  content: 'B3: desktop paints composing from App rows, refresh syncs preedit, drop with_preedit'
  status: pending
- id: b2
  content: 'B2: regression test for the X11 spot under the row; adjust margin only if the harness still fails'
  status: pending
- id: tests
  content: 'Regression tests: ime/tests/cancel.rs, caret.rs additions, aura-ui-terminal composing_tests.rs'
  status: pending
- id: checks
  content: fmt, clippy -D warnings, file-size check, cargo test -p aura-desktop and -p aura-ui-terminal
  status: pending
- id: harness
  content: Run ime_check harness (native) on x11 ibus/fcitx5/fcitx5-popup and sway; try Windows cross-check
  status: pending
- id: docs
  content: Update findings doc (B1-B3 fixed, new shots, limits, Windows), decision 24 note, changelog entry
  status: pending
- id: ship
  content: git_ship through the merge queue and report to COO2
  status: pending
---

# Fix native chat IME bugs B1-B3

Fix the three IME bugs RUS268's real-IME run found in the native chat input. B1 is ibus cancel on X11, B2 is X11 candidate windows over the text row, B3 is a long composition not wrapping. Each fix gets a regression test, then RUS268's harness is re-run on X11 and sway and its findings doc is updated.

## Todos

- [ ] git_start_task, merge origin/aura/real-ime-check-native-chat-rus268
- [ ] B1: control-character commits act as Enter/Tab/Backspace/Delete/Escape in Shell::ime_commit
- [ ] B1: X11 raw Escape -> CANCEL_GRACE deadline clears a stale preedit (device_event, ime::raw_key, pacing)
- [ ] B3: App::set_input_composing, composing spliced into shape(), InputRow.composing per row
- [ ] B3: desktop paints composing from App rows, refresh syncs preedit, drop with_preedit
- [ ] B2: regression test for the X11 spot under the row; adjust margin only if the harness still fails
- [ ] Regression tests: ime/tests/cancel.rs, caret.rs additions, aura-ui-terminal composing_tests.rs
- [ ] fmt, clippy -D warnings, file-size check, cargo test -p aura-desktop and -p aura-ui-terminal
- [ ] Run ime_check harness (native) on x11 ibus/fcitx5/fcitx5-popup and sway; try Windows cross-check
- [ ] Update findings doc (B1-B3 fixed, new shots, limits, Windows), decision 24 note, changelog entry
- [ ] git_ship through the merge queue and report to COO2

<!-- end of generated header: edit below -->

## Where things stand

RUS268's run (branch `aura/real-ime-check-native-chat-rus268`, not on main yet) tested `main` at `3c57694c0`. That was before RUS267's IME commit `b1368ee05` landed. Some of RUS268's findings are therefore partly out of date:

- **B2** may already be fixed. RUS267 now gives X11 the caret's bottom as the XIM spot (`shell/window/ime/mod.rs`, `ImeState::requests`). This was the fix the findings doc proposed. The harness has not run against it yet.
- **B3** is only partly handled. RUS267 keeps the caret, and so the IME rectangle, inside the box. The composed text itself is still placed on the caret's row only (`chat/input.rs::paint_row` / `with_preedit`) and is cut at the box edge. The App's wrap and the box height don't know it exists.
- **B1** is still open. I read winit 0.30.13's X11 code (`event_processor.rs`). ibus over XIM sends nothing when Escape cancels, so winit's own `is_composing` stays true. The next key is never sent as a `KeyboardInput`: winit looks up its text and sends `Preedit("")` then `Commit("\r")`. `Shell::ime_commit` types `\r` as a character, which becomes a newline. The Escape itself is filtered by XIM and never reaches the app as a window key. winit still reports it as a raw `DeviceEvent::Key` (XI2 raw events, on while the window has focus).

I'll start the branch from main and merge RUS268's branch into it. That brings in the harness, the demo transcript switch and the findings doc. I'll stay out of the grid path. The App-side change below only applies when `host_chat()` is on, so the grid chat never sees it.

## B1: ibus cancel on X11

There are two parts. Each one fixes a symptom on its own.

**Commits of control characters act as their keys.** In `Shell::ime_commit` (`shell/ime.rs`), committed text is split into runs:

- Plain text is typed as it is today.
- `\r` and `\n` go through `key_pressed` as Enter. A held Shift still makes it a newline.
- `\t` becomes Tab, `\u{8}` Backspace, `\u{7f}` Delete and `\u{1b}` Escape.
- Any other control character is dropped.

The duplicate-commit check (`already.ends_with(text)`) stays first. A system that sends both the Enter key and `Commit("\r")` still acts on it once. `Press::of` in `shell/keys.rs` stops being test-only so the commit path can build a named-key press. This fixes "Enter adds a line break instead of sending" on every platform.

**A swallowed Escape on X11 ends the drawn composition after a short wait.** The window gets a `device_event` handler (`shell/window/mod.rs`) that passes raw key presses to a new `ime::raw_key` (`shell/window/ime/mod.rs`). It acts only on X11 (`ImeState` knows `spot_only`) and only for Escape. It calls a new `Shell::ime_escape_heard(now)`, which records the time only while a preedit is shown.

Any IME event (preedit, commit, reset) clears that record. fcitx5's empty preedit clears it, and so does Mozc's revert from 日本 back to にほん. If nothing arrives within `CANCEL_GRACE` (150 ms), the shell drops its preedit and repaints. The grace is a shell deadline: `Shell::deadline` and `Shell::advance` in `shell/pacing.rs` take it into account. The wait avoids a one-frame flicker when Escape only steps a composition back.

I decided not to recreate the XIC to reset winit's stuck state. A new XIC isn't focused until the next FocusIn, which could leave ibus without an engine. So after an ibus cancel, arrow keys stay lost in winit until a text key is typed. The doc will record this as a limit.

## B2: X11 candidate windows over the text row

I expect RUS267's bottom spot to fix this. I'll check it with the harness on all three X11 cells (ibus, fcitx5 on-the-spot, fcitx5 popup). If a window still covers the row, I'll add a small margin under the caret in `ImeState::requests` and run again. A regression test in `shell/window/ime/tests/caret.rs` checks that on X11 the spot lies at or under the painted row's bottom, on the caret's x. It does so on a first row and on a wrapped, scrolled row. The other platforms still get the caret's top and size.

## B3: a long composition wraps with the text

The App lays out the input in cells and hands the rows over, so the fix is to make the App's wrap include the composition:

- `aura-ui-terminal` gets `App::set_input_composing(Option<(&str, Option<usize>)>)` in `app/host_chat/input.rs`. It stores the composed text and its clamped caret in `HostChat`, does nothing when the value is unchanged, and marks a redraw. It also drops the input's wheel scroll so the box follows the composition.
- In `renderer/input/` a new `composing.rs` adds the composed text to the displayed text at the cursor in `shape()`. This only happens while `host_chat()` is on and the prompt isn't masked (password, code, secret). The cursor goes to the composition's caret. The wrap, the box height (`input_rows`), scrolling and the caret then include the composition. `prompt_and_display` returns a small struct so the masked case is explicit. The placeholder is hidden while composing.
- `InputRow` (`view/chat/input.rs`) gets `composing: Option<Range<usize>>`, the bytes of that row the input method is composing. `renderer/input/native.rs` fills it for each row. A row's `start` stays an offset into what was typed, not counting composed characters.
- In `aura-desktop`, `chat/input.rs` stops inserting the preedit itself (`with_preedit` and the chip shifting are removed). It shades each row's `composing` range like a chip and keeps the caret bar on while composing. `InputCanvas.preedit` becomes `composing: bool`. `InputPainted::char_at` leaves out composed characters.
- `shell/refresh.rs::render_front` passes the shell's preedit to the front tab's App just before it renders. A tab switched away during a composition is set right again when it next renders.

## Tests

Every fix gets a test that fails without it.

- In `shell/window/ime/tests/`, a new `cancel.rs` covers B1:
  - An ibus-style cancel in X11 order: a raw Escape, no IME event, the grace passes. Then the preedit is gone, the input is unchanged, and `Preedit("")` plus `Commit("\r")` sends the message.
  - An update after a raw Escape keeps the composition.
  - A raw Escape off X11 does nothing.
  - `\u{8}` deletes a character, and Shift with `\r` makes a newline.
- `caret.rs` gets the B2 spot test.
- B3 is covered on both sides:
  - `caret.rs` checks that a long composition at the end of a nearly full line adds rows, its text spans them, no row passes the box, the caret area is on the last row inside the box, nothing is typed, and the rows return after a cancel.
  - The existing test `a_long_preedit_keeps_the_caret_in_the_box` is updated to match.
  - In `aura-ui-terminal`, `app/host_chat/composing_tests.rs` covers the composed text and its per-row ranges, row starts, the caret, a growing box, the placeholder, and that masked prompts and `host_chat` off ignore it.

## Checks and the real IME run

- Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `bash scripts/check_file_size.sh`, `cargo test -p aura-desktop` and `cargo test -p aura-ui-terminal`, all from `repos/aura-harness`.
- Run `python3 scripts/ime_check/run.py --install` once, then the harness on `--chat native` for x11 ibus, x11 fcitx5, x11 fcitx5-popup and sway fcitx5. Grid cells are skipped, since the grid is being removed.
- Update `docs/desktop-native-chat-ime.md`: mark B1-B3 fixed with the new results table and replace the screenshots. Note the winit arrow-key limit. Say what was and wasn't checked on Windows. If mingw can be installed, also run the `x86_64-pc-windows-gnu` cross-check. B3 and the control-character commits are platform-independent and covered by unit tests. The raw-Escape rule is X11-only, and no real Windows IME can be run.
- Add a line to decision 24 in `docs/desktop-native-chat.md` and write a changelog entry in `repos/aura-harness/changelog.d/<branch>.md`.
