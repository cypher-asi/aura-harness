# Typing through a real input method in the native chat

Status: run on 2026-12-03 against `main` at `3c57694c0` plus this
branch's transcript switch, which doesn't change the input. This is the
end-to-end check that decision 20 of
[`desktop-native-chat.md`](desktop-native-chat.md) (IME, phase 9b) left
open: real input methods, driven by a script, on X11 and Wayland. The
native chat panel and the grid chat (`AURA_DESKTOP_NATIVE_CHAT=0`) both
went through the same steps. RUS267 covers the same input code at unit
level. This run changes none of that code; section 5 lists what it
found for RUS267.

**Update, later on 2026-12-03: B1, B2 and B3 are fixed** (RUS284, on
top of RUS267's fixes). Section 8 has what changed and the run after
the fixes: every check passes on X11 (ibus, fcitx5 both styles) and on
sway, but one. ibus over XIM still puts a tall candidate list over the
text row when the screen has no room for it under the caret, which no
spot given through XIM can avoid (section 8.3). Sections 1 to 7 are the
first run, as it was.

The script lives in [`scripts/ime_check/`](../scripts/ime_check/README.md).
To run it again (for example once RUS267's fixes land):

```sh
cd repos/aura-harness
python3 scripts/ime_check/run.py --install    # once
python3 scripts/ime_check/run.py --winit-probe
```

## 1. What ran

| Cell | Display server | Input method | How the app hears it |
|---|---|---|---|
| x11 ibus | Xvfb 1600x1000 | ibus 1.5.29, ibus-mozc 2.28, ibus-libpinyin 1.15 | XIM (winit 0.30.13 speaks only XIM on X11) |
| x11 fcitx5 | Xvfb | fcitx5 5.1.7, fcitx5-mozc, fcitx5-chinese-addons (pinyin), XIM on-the-spot | XIM; the app draws the preedit |
| x11 fcitx5-popup | Xvfb | the same, with fcitx5's default XIM style | XIM; fcitx5 draws the preedit in its own window and sends only commits |
| sway fcitx5 | sway 1.9 headless, pixman | fcitx5 over input-method-v2 | text-input-v3 |
| weston | weston 13 headless | (probe only) | weston offers only `zwp_text_input_manager_v1`, which winit doesn't speak, so no IME run is possible there |

Every cell ran the native panel and the grid chat with the app's
`--demo` session, drawn on the CPU. Keys went in through the display
server: xdotool (XTEST) on X11 and wtype (virtual-keyboard-v1) on sway.
So every key passed through the real input method and its engine.
`--winit-probe` also ran the same keys into a bare winit 0.30.13
window that logs every IME event. That separates what the app does from
what winit and the input method send.

The native panel took the input method in every cell, so the demo's
chat had a conversation on screen: at the time the input was handed
over, and an input method allowed, only beside one. A chat with no
messages, one loading, an empty channel's welcome and the TERMINAL
tab's prompt have taken it since (decision 25 of
[`desktop-native-chat.md`](desktop-native-chat.md)); this run did not
cover them, step 10 of the
[checklist](desktop-native-chat-ime-checklist.md) does.

The scenario (`steps.py`):

1. Mozc: `nihon`, Space, Space (candidate list), Up, Enter commits 日本.
2. Pinyin: `zhongwen`, Space commits 中文.
3. Mozc: `kana`, Escape cancels it, Enter sends: want `日本中文`.
4. Mozc: `nihon`, Backspace (preedit にほ), Enter commits it and must
   not send, then Enter sends: want `にほ`.
5. Mozc: `nihongo` x10 + Enter, five times (200 wide characters), then
   `nihongo` x6 left composing at the end of the line, Escape, Enter
   sends: want the 200 characters.

## 2. How pass and fail were decided

No result depends on someone looking at a screenshot:

- **Sent text.** `AURA_DESKTOP_DEMO_TRANSCRIPT=<file>` (new, demo
  session only) appends every sent message to a file. The three messages
  are compared byte for byte.
- **Inline preedit.** The native input shades composed text
  (`chat/input.rs`). Each composing frame is compared with the frame
  before it, and the shade must be the main change in the input box.
- **Candidate window.** On X11, xdotool lists the input method's
  windows. Each must sit above or below the input's text row without
  covering it. sway 1.9 draws no input method popups, so on sway the
  app's `set_cursor_rectangle` requests (from `WAYLAND_DEBUG=client`)
  must lie on the text row inside the box.
- **Wrap.** The committed line spans three or more rows, and no text
  passes the box's right edge.
- OCR (tesseract jpn and chi_sim) of the shade is added to the details
  as a hint only.

## 3. Results

| Check | x11 ibus native | x11 ibus grid | x11 fcitx5 native | x11 fcitx5 grid | x11 fcitx5-popup native | x11 fcitx5-popup grid | sway fcitx5 native | sway fcitx5 grid |
|---|---|---|---|---|---|---|---|---|
| Japanese commit (日本) | pass | fail | pass | fail | pass | fail | pass | fail |
| Chinese commit (中文) | pass | fail | pass | fail | pass | fail | pass | fail |
| Cancel sends nothing of the composition | **fail** (B1) | fail | pass | fail | pass | fail | pass | fail |
| Cancel clears the drawn preedit | **fail** (B1) | fail | pass | fail | pass | fail | pass | fail |
| Backspace inside a composition | pass | fail | pass | fail | pass | fail | pass | fail |
| Enter inside a composition commits, doesn't send | pass | fail | pass | fail | pass | fail | pass | fail |
| Preedit drawn inline | 3/6 seen, 3 under the IM's window (B2) | fail | 4/6 seen, 2 under the IM's window (B2) | fail | 0/6, fcitx5 draws it | fail | pass, 6/6 | fail |
| Candidate window beside the caret | **fail** (B2) | fail | **fail** (B2) | fail | **fail** (B2) | fail | n/a, sway draws none | n/a |
| Cursor rectangle on the text row | - | - | - | - | - | - | **fail** (B3) | fail |
| Wide text wraps inside the box | pass | fail | pass | fail | pass | fail | pass | fail |
| Long composition stays inside the box | n/a, under the IM's window | fail | n/a | fail | n/a | fail | **fail** (B3) | fail |
| All three messages exactly right | fail (B1) | fail | pass | fail | pass | fail | pass | fail |

The grid baseline fails every check, and that is expected: the grid
chat never allows an input method (`Shell::wants_ime` is false without
the native input). The keys reached it as Latin letters, and it sent
`nihon  `, `zhongwen kana`, `niho`, and so on. **The native panel is
ahead of the grid on every check, in every cell.** Removing the grid
fallback loses no IME behavior.

Screenshots (the bottom of the window; full frames are in each run's
`target/ime-check/<run>/<cell>/shots/`):

| | |
|---|---|
| ![sway, Mozc composing にほn, shaded inline](desktop-native-chat-ime/sway-native-jp-preedit.png) sway: Mozc composing, drawn inline at the caret | ![sway, Pinyin composing](desktop-native-chat-ime/sway-native-zh-preedit.png) sway: Pinyin composing `zhong wen` |
| ![sway, 日本 committed](desktop-native-chat-ime/sway-native-jp-commit.png) sway: 日本 committed | ![sway, 200 wide characters wrapped](desktop-native-chat-ime/sway-native-wrap.png) sway: 200 wide characters wrap over six rows |
| ![X11 ibus, Mozc candidate list above the caret](desktop-native-chat-ime/x11-ibus-native-candidates.png) X11 ibus: Mozc's candidate list opens above the caret | ![X11 fcitx5, candidate list](desktop-native-chat-ime/x11-fcitx5-native-candidates.png) X11 fcitx5: the same with fcitx5 |
| ![X11 ibus grid: raw Latin keys](desktop-native-chat-ime/x11-ibus-grid-jp-preedit.png) grid baseline: `nihon` typed as Latin, no IME | ![sway grid wrap](desktop-native-chat-ime/sway-grid-wrap.png) grid baseline: the "wide" line is Latin |

## 4. What works

- Preedit, commit, conversion and the candidate list's choice reach the
  App correctly with ibus and fcitx5 on X11 and with fcitx5 on Wayland:
  日本 and 中文 committed every time, never twice and never as Latin.
  The duplicate-commit rule (`shell/ime.rs`) didn't drop or double
  anything.
- Backspace inside a composition edits the composition. Enter inside a
  composition commits and doesn't send; only the next Enter sends.
- On Wayland the composed text is drawn inline at the caret in every
  composing moment, shaded like a chip, and a cancel clears it.
- Committed wide text wraps inside the input box.

## 5. Bugs found (for RUS267)

All three are fixed; section 8 says how.

**B1 (fixed, section 8.1). ibus on X11: after Escape cancels a composition, the old preedit
stays on screen and the next Enter types a line break instead of
sending.**
Repro: X11, ibus with Mozc, type `kana`, then Escape, then Enter.
Expected: the input shows what it had before `kana`, and Enter sends it.
Seen: かな stays drawn, shaded, after the Escape
(![after Escape](desktop-native-chat-ime/x11-ibus-native-cancel-after.png)).
Enter then arrives as `Ime::Commit("\r")`. `Shell::ime_commit` types
`\r` as a character, which becomes a newline, so the message isn't
sent. It goes out later as `日本中文\nにほ`.
The bare winit probe gets the same events: no empty `Preedit` after
the Escape, then `Commit("\r")`. So the source is ibus's XIM side plus
winit, but only the app can work around it. Two possible fixes:
- Treat a commit that is only `\r` or `\n` as an Enter key.
- Treat a commit that arrives without a preedit having been composed
  for it as ending the composition.

fcitx5 sends an empty preedit on Escape, and every check passes there.

**B2 (fixed but for ibus's tall list, section 8.3). X11: the input method's windows cover the input's text row.**
Repro: X11, ibus or fcitx5 (any style), type `nihon` or `zhongwen`.
Seen: ibus's suggestion and lookup windows open at y=790, the top of
the caret (the text row is y 791-806). fcitx5's open at y=800, over
the row
(![fcitx5 window over the row](desktop-native-chat-ime/x11-fcitx5-native-jp-preedit.png),
![ibus Pinyin](desktop-native-chat-ime/x11-ibus-native-zh-preedit.png)).
With fcitx5's default XIM style, the composed text is shown only in
that window, which hides the input's text
(![fcitx5 default style](desktop-native-chat-ime/x11-fcitx5-popup-native-jp-preedit.png)).
Mozc's long candidate list opens above the caret only because there is
no room below it.
Why: on X11 winit sends only the top-left of `set_ime_cursor_area` as
the XIM spot and drops its size (`x11/window.rs`, `ImeRequest::Position`).
`shell/window/ime.rs` passes the caret's top.
A fix in the app: on X11, pass the caret's bottom (`y + height`) as the
position, so the windows open under the text row.

**B3 (fixed, section 8.2). A long composition at the end of the line isn't wrapped: it runs
past the input box's right edge, where it is cut off, and the cursor
rectangle goes outside the box.**
Repro: sway (or any display), type wide text until the line is nearly
full, then compose `nihongo` x6 without committing.
Seen: the composition is drawn on the caret's row up to the box's edge
(x 986) and cut there
(![long preedit](desktop-native-chat-ime/sway-native-long-preedit.png)).
The app sends cursor rectangles up to x=1124, and up to x=1293 while
the 70-character compositions of step 5 are typed: past the box, into
the side panel.
Committed text wraps correctly. Only the preedit is laid out on one
line (`chat/input.rs::paint_row` puts it into the caret's row, and the
App's wrap doesn't know it exists).
So the candidate window, on a compositor that draws one, would be
placed off the input.

The run found no case of a key leaking into the App during a
composition, a doubled commit or a lost commit.

## 6. Limits of this run

- **Wayland candidate window.** sway 1.9 doesn't draw
  `zwp_input_popup_surface_v2`, so no candidate window could be
  screenshotted on Wayland. Only the rectangle the app asks for was
  checked (B3).
- **Other compositors.** weston 13 offers only text-input-v1, which winit
  0.30 doesn't speak, so the native IME can't work under weston at all.
  wayfire 0.9 has an input method relay, but it needs a DRM device
  even headless, and this machine has none. KDE and GNOME weren't
  tried.
- **GPU path.** The app drew on the CPU (`AURA_DESKTOP_RENDERER=cpu`).
  The input is painted from the same quads either way, so the GPU path
  should look the same.
- **Engines.** Japanese (Mozc) and Chinese (libpinyin, fcitx5 pinyin)
  only. Korean (Hangul, which commits per syllable) and other scripts
  weren't run.

## 7. Windows

No Windows machine, VM or CI runner is reachable from here (CI runs only
`ubuntu-latest`). So **nothing was verified with a real Windows input
method.** What was done instead:

- **Cross-compile.** `cargo check -p aura-desktop --target
  x86_64-pc-windows-gnu` passes (details under "Cross-compile result"
  below).
- **Review of winit 0.30.13's Windows IME path**
  (`platform_impl/windows/event_loop.rs`, `ime.rs`, `window.rs`)
  against what Linux showed:
  - `WM_IME_COMPOSITION` sends `Preedit(text, cursor)` for the
    composition string and `Preedit("")` + `Commit(text)` for the
    result string. These are the events the app handled correctly on
    Linux. winit doesn't call `DefWindowProc` there, and it clears
    `ISC_SHOWUICOMPOSITIONWINDOW`, so Windows draws no composition
    window of its own. The app's inline preedit is the only one, as on
    Wayland.
  - `WM_IME_ENDCOMPOSITION`, which cancel also sends, ends with
    `Ime::Disabled`, and `shell/window/ime.rs` turns that into an empty
    preedit. **B1 should not happen on Windows.**
  - `set_ime_cursor_area` sets `CANDIDATEFORM` with `CFS_EXCLUDE` and
    the whole caret rectangle, so Windows keeps the candidate window off
    the caret. **B2 should not happen on Windows.** The position is
    physical pixels, scaled by the window's factor.
  - Keys during a composition arrive as `VK_PROCESSKEY`
    (`NamedKey::Process`). `shell/keys.rs` maps that to nothing, and
    `ime_takes` holds keys while a preedit is shown. A key can't leak.
  - **B3 applies on Windows too.** It is in the app's layout, not the
    platform.
- **Still unverified on Windows:** any real IME (Microsoft IME
  Japanese, Microsoft Pinyin, Google Japanese Input, ATOK, Korean);
  TSF-only IMEs; where the candidate window really appears, including at
  125% and 150% scaling; whether some IME sends both `WM_CHAR` and a
  result string (the duplicate-commit rule's case); Enter and Backspace
  in a composition. A person with Windows can do this with the same
  steps as section 1 in about ten minutes.

### Cross-compile result

`cargo check -p aura-desktop --target x86_64-pc-windows-gnu` finishes
(mingw-w64 13 with the posix thread model, which rocksdb's C++ needs,
and NASM for aws-lc-sys). aura-desktop has no warnings on Windows.
`aura-app` has 5 and `aura-engine-cloud` has 1: Linux-only helpers
that are never used on Windows, such as `parse_cmdline` in
`event_loop/os_processes.rs`. CI doesn't build Windows, so nobody sees
them; they aren't IME-related. This shows that the IME code compiles
for Windows. It doesn't show that the IME code runs there.

## 8. After the fixes (RUS284)

The same scenario, run again on the fixed native panel (grid cells left
out: the grid is being removed). Three changes to the check came with
it: the judge no longer takes an input method window's border for the
input box (`find_box` skips pixels under those windows), the
fcitx5-popup cell's inline-preedit checks say n/a (fcitx5 draws the
composition itself in that style and the app is told nothing of it),
and `IME_CHECK_SCREEN=WxH` and `IME_CHECK_RUST_LOG` let a run use
another screen size and log level. The app now logs each input method
event's kind and length (never its text) at debug.

| Check | x11 ibus | x11 fcitx5 | x11 fcitx5-popup | sway fcitx5 |
|---|---|---|---|---|
| Japanese commit (日本) | pass | pass | pass | pass |
| Chinese commit (中文) | pass | pass | pass | pass |
| Cancel sends nothing of the composition | **pass** (B1) | pass | pass | pass |
| Cancel clears the drawn preedit | **pass** (B1) | pass | pass | pass |
| Backspace inside a composition | pass | pass | pass | pass |
| Enter inside a composition commits, doesn't send | pass | pass | pass | pass |
| Preedit drawn inline | **pass, 6/6** | **pass, 6/6** | n/a, fcitx5 draws it | pass, 6/6 |
| Candidate window beside the caret | 5/6 (B2, see 8.3) | **pass, 6/6** (B2) | **pass, 6/6** (B2) | n/a |
| Cursor rectangle on the text row | - | - | - | pass |
| Wide text wraps inside the box | pass | pass | pass | pass |
| Long composition stays inside the box | **pass** (B3) | **pass** (B3) | n/a | **pass** (B3) |
| All three messages exactly right | **pass** | pass | pass | pass |

| | |
|---|---|
| ![ibus, after Escape](desktop-native-chat-ime/fixed-x11-ibus-native-cancel-after.png) ibus: Escape cancelled かな, the input is as before | ![ibus Pinyin, window under the row](desktop-native-chat-ime/fixed-x11-ibus-native-zh-preedit.png) ibus Pinyin: its window opens under the text row |
| ![fcitx5, window under the row](desktop-native-chat-ime/fixed-x11-fcitx5-native-jp-preedit.png) fcitx5: composing inline, its window under the row | ![ibus, long composition wrapped](desktop-native-chat-ime/fixed-x11-ibus-native-long-preedit.png) ibus: the long composition wraps onto a row of its own |
| ![sway, long composition wrapped](desktop-native-chat-ime/fixed-sway-native-long-preedit.png) sway: the same, shaded across both rows | ![ibus, Mozc's list over the row](desktop-native-chat-ime/fixed-x11-ibus-native-candidates.png) ibus: Mozc's list, too tall to fit under the caret, put over the row (8.3) |

### 8.1 B1: ibus's silent cancel

The app's log of input method events (by kind and length) showed more
than B1. ibus over XIM says when a composition starts but never that it
ended, and winit, which ends one on a commit, drops what ibus draws of
the next: after the first commit with no engine switch between, every
composition was drawn only in ibus's own window (the first run's
"under the IM's window" for `bs_preedit` and `long_preedit`). Fixed in
`shell/ime.rs` and `shell/window/ime/`:

- **A commit's control characters act as their keys.** `\r` and `\n`
  are Enter (Shift+Enter still makes a line), `\t` Tab, `\u{8}`
  Backspace, `\u{7f}` Delete, `\u{1b}` Escape; other control characters
  are dropped. A winit stuck composing sends Enter as `Commit("\r")`,
  and that now sends.
- **An Escape nobody answers ends the composition shown.** On X11 the
  window hears keys raw too (`device_event`), so it sees the Escape
  ibus took. If no preedit or commit follows within `CANCEL_GRACE`
  (150 ms), the composition shown is dropped. Mozc stepping back from a
  conversion, or fcitx5's empty preedit, answers in time and nothing
  else happens.
- **The input method is started afresh** after such a cancel, and with
  ibus (`XMODIFIERS` picks it) after every commit: the window stops
  allowing it and allows it again, which on X11 is a new input context.
  ibus then composes on the spot again and winit stops taking keys as
  commits. winit applies that only on the display's next event, and a
  key typed first would go to the old context, so the window sets its
  title again to make one at once.

### 8.2 B3: a long composition wraps

The App wraps the input, so it now wraps the composition too:
`App::set_input_composing` (the shell passes its preedit before each
render) sets it into the text at the cursor while the chat is hosted
and the prompt isn't masked. Rows, the box's height, scrolling and the
caret all include it; each `InputRow` says which of its bytes are
composed (`composing`), and the native input shades those instead of
setting the preedit into the caret's row itself. A row's `start` still
counts typed characters only, so a click lands where it should. The
grid chat never shows a composition (it allows no input method).

### 8.3 B2: X11's spot, and what XIM can't do

RUS267 already gave X11 the caret's bottom as the spot, and with it
fcitx5 (both styles) passes every time, and ibus's windows that open
under the spot do too. ibus puts a window that doesn't fit under the
spot on the screen with its bottom at the spot, though: XIM gives it a
point, no height, so it can't step over the caret. With the spot at the
row's bottom such a window covers the row; with the spot at the row's
top, windows that fit under it do. No point keeps both off the row.

On the 1000-pixel screen Mozc's 226-pixel list doesn't fit under the
caret, so it covers the row (the 5/6 above). The window measures the
room on the screen under the caret and gives the caret's top only when
not even ibus's smallest window (about two and a half caret heights)
would fit under it (`CRAMPED_ROWS`, two caret heights). A run on an
860-pixel screen (52 pixels under the caret) first tried the top below
four caret heights: four of five windows then covered the row, against
two with the bottom, so the bar is two.

Fixing it for good needs a caret rectangle, not a spot: GTK's ibus
module and Wayland's text-input-v3 send one. winit 0.30 speaks only XIM
on X11.

### 8.4 Windows

Nothing more could be run on Windows than in section 7. What this
change means there:

- **B3's fix runs on Windows** as on Linux: the wrap is the App's and
  the shading the native panel's, neither platform code. The unit tests
  (`shell/window/ime/tests/wrap.rs`, `app/host_chat/composing_tests.rs`)
  cover it.
- **The control-character commits run on Windows** too, should an IME
  commit `\r`. None was seen to.
- **The raw Escape, the grace and the restart are X11's only**
  (`ImeState::raw_key` and the ibus check need X11's spot-only window).
  winit doesn't send raw keys on Windows the same way, and Windows ends
  a cancelled composition itself (section 7).
- The new calls (`DeviceEvent`, `Window::set_title`, `inner_position`,
  `current_monitor`) are winit's cross-platform API.
  `cargo check -p aura-desktop --target x86_64-pc-windows-gnu` passes
  with this change (mingw-w64 with posix threads and NASM, as in section
  7): no warnings in aura-desktop or aura-ui-terminal, and the same six
  Linux-only ones in aura-app and aura-engine-cloud as before. That
  shows the change compiles for Windows, not that it runs there; a
  person with Windows still needs the checklist's steps, now step 9
  (a long composition wraps) included.

## Decisions

- **IME doesn't block removing the grid fallback.** The grid has no IME
  at all, and the native panel passes or beats it on every check
  (section 3). B1 to B3 are bugs in the native panel, to fix whatever
  happens to the grid.
- **The check isn't in CI.** It needs about 20 minutes, apt packages
  and real time waits. Run it by hand when the input or winit changes.
- **The transcript switch stays.** It writes only when
  `AURA_DESKTOP_DEMO_TRANSCRIPT` is set, and only in the demo session.
- **ibus is started afresh after every commit** (section 8.1). A new
  input context costs a round trip or two; without it every
  composition after the first commit is drawn only in ibus's window.
  fcitx5 isn't restarted: it says when a composition ends, and its
  input state can be per context.
- **The cancel waits 150 ms** for the input method's answer before it
  drops the composition shown: long enough for a local input method,
  short enough not to be seen.
- **ibus's tall list over the row stays a known limit** (section 8.3)
  rather than a guess at its height: no spot avoids it, and the room
  rule only switches when nothing fits under the caret.
