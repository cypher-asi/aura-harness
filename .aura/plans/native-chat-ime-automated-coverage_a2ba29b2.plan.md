---
name: 'Native chat IME: automated coverage'
overview: 'Audit of the native chat''s IME path found six gaps: a composition can get stuck and swallow every key, the preedit cursor isn''t clamped, the X11 candidate window lands on the caret line, preedit updates wait behind streamed replies, and two smaller ones. The plan fixes them in `aura-desktop`, drives synthetic winit IME sequences through the shell in tests, and adds a short manual checklist for Windows, Wayland and X11 next to `docs/desktop-native-chat.md`.'
created_at: 2026-12-03T05:54:18Z
author: c5dc9004ec892a094381245dfa0a4f1defc0eb12c644f1ee3ac75015b8c5b157
model: claude/claude-opus-5-5
machine: aura-rus267-c5dc
todos:
- id: shell-ime-fixes
  content: 'Shell IME fixes: ime_reset, focus loss, input gone, typed cleared on preedit, commit settles'
  status: pending
- id: paint-clamps
  content: Clamp the preedit cursor and the caret x in chat/input.rs paint_row; add row_text test helper
  status: pending
- id: window-ime
  content: Split window/ime into a module; pure ImeState::requests with X11 spot at caret bottom; heard takes now
  status: pending
- id: pacer-preedit
  content: Count Ime::Preedit as input in window/pacing.rs, with a tokio test
  status: pending
- id: ime-tests
  content: Add window/ime/tests (compose.rs, caret.rs) with synthetic IME sequences; update native_input.rs
  status: pending
- id: docs
  content: Write docs/desktop-native-chat-ime-checklist.md, decision 24 in desktop-native-chat.md, changelog entry
  status: pending
- id: checks-ship
  content: Run fmt, clippy -D warnings, aura-desktop and aura-ui-terminal tests, file size check; git_ship
  status: pending
---

# Native chat IME: automated coverage

Audit of the native chat's IME path found six gaps: a composition can get stuck and swallow every key, the preedit cursor isn't clamped, the X11 candidate window lands on the caret line, preedit updates wait behind streamed replies, and two smaller ones. The plan fixes them in `aura-desktop`, drives synthetic winit IME sequences through the shell in tests, and adds a short manual checklist for Windows, Wayland and X11 next to `docs/desktop-native-chat.md`.

## Todos

- [ ] Shell IME fixes: ime_reset, focus loss, input gone, typed cleared on preedit, commit settles
- [ ] Clamp the preedit cursor and the caret x in chat/input.rs paint_row; add row_text test helper
- [ ] Split window/ime into a module; pure ImeState::requests with X11 spot at caret bottom; heard takes now
- [ ] Count Ime::Preedit as input in window/pacing.rs, with a tokio test
- [ ] Add window/ime/tests (compose.rs, caret.rs) with synthetic IME sequences; update native_input.rs
- [ ] Write docs/desktop-native-chat-ime-checklist.md, decision 24 in desktop-native-chat.md, changelog entry
- [ ] Run fmt, clippy -D warnings, aura-desktop and aura-ui-terminal tests, file size check; git_ship

<!-- end of generated header: edit below -->

## How IME works today

The native input's IME code is in `crates/surface/aura-desktop`, not in `crates/ui`. `shell/window/ime.rs` handles the window side. `ImeState::follow` runs in every `about_to_wait`. It allows IME while `Shell::wants_ime()` is true, which means the App has a hosted input box (`hosted_input().is_some()`), and it sends `set_ime_cursor_area` from the caret painted last. `heard` maps winit's `Ime` events onto the shell. `shell/ime.rs` keeps the preedit and does three things:

- It takes every key while a preedit is shown (`ime_takes`).
- It types a commit through `tui.handle_key(Char)`.
- It drops a commit that repeats the text the last key typed.

`chat/input.rs::paint_row` puts the preedit into the caret's row, shades it like a chip and puts the caret at the preedit's cursor. The old grid chat had no IME at all: winit's `Ime::Commit` was only seen by frame pacing, and IME was never allowed. So the grid chat has nothing to borrow from.

I read winit 0.30.13's platform code to see the real event order on each platform:

- **Windows:** during composition, keys arrive as `NamedKey::Process` with no text. A commit is `Preedit("")`, then `Commit`, then `Disabled` at the end of every composition. A cancel is `Preedit("")` then `Disabled`.
- **X11:** keys aren't delivered while composing. The end of a composition is `Preedit("")` then `Commit`. `set_ime_cursor_area` uses only the position as the XIM spot and ignores the size.
- **Wayland:** keys go to the IME. One `done` can carry `Preedit("")`, `Commit` and the next `Preedit` together. A focus leave sends `Disabled`.

## Gaps found

These checks already work: the preedit is replaced, not appended; a commit inserts at the App's caret and clears the preedit; an empty preedit clears it; Enter, Backspace, arrows and Esc during composition are taken; and the App wraps and moves the caret over wide characters by display width (`input_wrap.rs`). These gaps need fixing:

1. **A stuck composition kills the keyboard.** The preedit is cleared only by an IME event. If focus is lost on X11, or the input box goes away mid-composition, no such event may come. Every later key is then swallowed by `ime_takes`. `Ime::Enabled` doesn't reset anything either.
2. **A commit can be dropped by mistake.** The "commit repeats the last key" check survives a preedit in between. For example: type `a` as a plain key, then compose and commit `a`, and the commit is lost.
3. **The preedit cursor isn't clamped.** A cursor past the preedit's end, which some IMEs send, puts the caret and the candidate window into the text after it.
4. **A long preedit runs off the input box.** The caret, and so the candidate window, can end up past the box's right edge or off the window.
5. **On X11 the candidate window lands on the caret line.** The spot is the caret's top, and X11 ignores the area's height, so the candidate list covers the line being composed.
6. **Preedit updates wait behind streamed replies.** Preedit isn't counted as input by the pacer (`window/pacing.rs` counts only `Commit`). On X11 and Wayland, keys aren't delivered while composing, so composing during a streamed reply waits behind the session's commands.

A smaller issue: a commit skips `settle`. That means the App's events (for example a mention lookup started by a committed `@`) aren't forwarded until the next key, and the caret blink isn't restarted.

## The fixes

In `shell/ime.rs`:

- Add `Shell::ime_reset()`, which clears the preedit and the remembered key text and marks the shell dirty if anything was shown.
- `heard` calls `ime_reset()` for both `Ime::Enabled` and `Ime::Disabled`.
- `Shell::focused(false)` in `shell/mod.rs` also calls `ime_reset()`.
- `ime_takes` lets a key through and resets when a preedit is still set but `wants_ime()` is false.
- `ime_preedit` clears the remembered key text whenever a preedit that isn't empty arrives, so a composed commit is always typed.
- `ime_commit(text, now)` restarts the caret blink and ends with `settle`, as a key does.
- `heard` gains a `now` argument, and `window/mod.rs` passes `Instant::now()`.

In `chat/input.rs::paint_row`:

- Clamp the preedit cursor to a character boundary inside the preedit, using `select::clamp`.
- Clamp the caret's x into the row's frame (`right - 2.0`), so the caret bar and the candidate window stay in the box. The preedit text itself is still cut at the edge until it is committed. This is a known limit, noted in the checklist.

In `shell/window/ime.rs`, which becomes `shell/window/ime/mod.rs`:

- Move the decision into a pure `ImeState::requests(wants, area, spot_only)`. It returns up to two requests: `Allow(bool)` and `Area(Point, Size)`. `follow` applies them to the window. This lets the enable and area logic be tested without a window.
- `spot_only` is true when the window's raw handle is Xlib or Xcb (`winit::raw_window_handle`). In that case the area's position is the caret's bottom, so XIM puts the candidate list under the line. Windows and Wayland keep the caret's full rectangle, so a candidate window that flips above the line near the screen's bottom doesn't cover it.

In `window/pacing.rs`, `heard` also counts `Ime::Preedit` as input.

## Tests

The synthetic IME tests go in `shell/window/ime/tests/`: a `mod.rs` with a native-chat stage helper (stage, seed, `set_host_chat(true)`, two draws), plus `compose.rs` and `caret.rs`, each under 500 lines. Events go through `super::heard(...)` as winit `Ime` values, and keys go through `Shell::key_from_window`. A `#[cfg(test)] InputPainted::row_text(index)` helper reads what was painted.

`compose.rs` covers:

- A Japanese composition in Windows order: `Enabled`, preedits `n`, `に`, `にh`, `にほ`, `にほん`, the conversion `日本` with a `(0, 6)` cursor, then `Preedit("")`, `Commit("日本")`, `Disabled`. Each painted row shows only the latest preedit at the caret. The App's input is empty until the commit and `日本` once after it.
- A commit inside existing text: `ab`, Left, compose, commit. The result is `a日本b`, and painted it is `aにほんb` while composing.
- A cancelled composition with Esc pressed: the input and session events are unchanged, and typing works afterwards.
- Enter, Backspace and the arrows during composition: no `UserMessage` is sent and nothing is edited. After the commit, Enter sends `hello 日本`.
- A Windows `NamedKey::Process` press types nothing.
- A Wayland-style commit followed at once by the next preedit (Korean `한`, then `ㄱ`).
- Fixes 1 and 2, each with a test that fails without its fix: focus lost mid-composition no longer swallows keys; the input box going away with a preedit set no longer swallows keys; and a key `a` followed by a composed commit `a` gives `aa`.

`caret.rs` covers:

- Committing about 120 CJK characters wraps the input into several rows with consistent starts. The caret is on the last row at its end. Backspace removes one character, and Left then a commit inserts before the last character.
- The IME area moves right as text is typed, follows the preedit cursor (start before end), puts an out-of-range cursor at the preedit's end (fix 3), and stays inside the row for a 200-character preedit (fix 4). It moves to a lower row when the caret wraps, and back up after Ctrl+Up scrolls the input. It stays inside the input row after `resized` to a smaller window and at scale 2.
- `requests` asks to allow IME and sends the area once, sends nothing while nothing changed, resends the area when it moves, disallows IME when the input goes, resends the area when IME is allowed again, and uses the caret's bottom when `spot_only` is set (fix 5).

In `window/tests.rs`, a tokio test copies `the_frame_that_shows_a_key_goes_before_the_commands_waiting` with a preedit in place of the key, so the waiting command is held for the frame (fix 6). In `pointer/tests/native_input.rs`, the existing tests are updated for the new `ime_commit` argument.

## Docs and checklist

- Add `docs/desktop-native-chat-ime-checklist.md`. It has a few steps per platform: Windows with Microsoft Japanese IME and Korean, Wayland with IBus or fcitx5 on GNOME and KDE, and X11 with IBus or fcitx5. The steps check inline preedit and its replacement, the candidate window under the caret (and on X11 not covering the line), commit once, a commit mid-text, Esc cancel, Enter while composing not sending, Alt+Tab mid-composition then plain typing, resize and 150% scaling, a full row of CJK wrapping inside the box, and the known long-preedit limit. It ends with what to report and the `AURA_DESKTOP_NATIVE_CHAT=0` fallback, plus a list of what the tests already cover.
- Add decision 24 ("IME, checked before the manual pass") to `docs/desktop-native-chat.md`, describing the fixes and linking the checklist, and note it in the progress table.
- Add the changelog entry `changelog.d/native-chat-ime-automated-coverage-rus267.md` under Fixed.

## Checks

Run these from `repos/aura-harness`:

- `cargo fmt`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-desktop` and `cargo test -p aura-ui-terminal`
- `bash scripts/check_file_size.sh`

Then ship through the merge queue, which runs the whole workspace.
