---
name: Real IME end-to-end check of the native chat
overview: Drive real input methods (ibus and fcitx5 with Mozc and Pinyin) into aura-desktop's chat box under Xvfb and headless sway, judge each IME check automatically against the native panel and the grid baseline, and land the re-runnable script and a results doc with screenshots. Windows gets a compile check and a review of winit's IME path, with what stays unverified stated plainly.
created_at: 2026-12-03T05:52:37Z
author: 0d97525258ecf203014654522e491b9e74f415dde80aa5b4c3c0b9ee66e968a2
model: claude/claude-opus-5-5
machine: aura-rus268-0d97
todos:
- id: branch
  content: git_start_task for the IME check and install the apt packages
  status: pending
- id: transcript
  content: Split demo fixtures into demo/script.rs and add demo/transcript.rs with AURA_DESKTOP_DEMO_TRANSCRIPT and tests
  status: pending
- id: build
  content: Build aura-desktop and confirm it starts under Xvfb and sway with the CPU renderer
  status: pending
- id: sessions
  content: Write scripts/ime_check sessions.py for Xvfb, sway, weston probe, dbus, ibus and fcitx5
  status: pending
- id: steps
  content: 'Write steps.py: the scenario with xdotool/wtype keys and import/grim screenshots'
  status: pending
- id: judge
  content: 'Write judge.py: transcript, preedit, candidate, wrap and long-preedit checks plus advisory OCR'
  status: pending
- id: run-matrix
  content: 'Run the matrix: X11 ibus, X11 fcitx5, sway fcitx5, weston probe, each native and grid'
  status: pending
- id: windows
  content: 'Windows: cross-target cargo check and review of winit''s Windows IME path'
  status: pending
- id: doc
  content: Write docs/desktop-native-chat-ime.md with results, screenshots, bugs and Windows gaps; link it from desktop-native-chat.md
  status: pending
- id: verify-ship
  content: fmt, clippy -D warnings, tests, file size check, changelog fragment, git_ship
  status: pending
- id: report
  content: Report to COO2 with pass/fail summary and bugs for RUS267
  status: pending
---

# Real IME end-to-end check of the native chat

Drive real input methods (ibus and fcitx5 with Mozc and Pinyin) into aura-desktop's chat box under Xvfb and headless sway, judge each IME check automatically against the native panel and the grid baseline, and land the re-runnable script and a results doc with screenshots. Windows gets a compile check and a review of winit's IME path, with what stays unverified stated plainly.

## Todos

- [ ] git_start_task for the IME check and install the apt packages
- [ ] Split demo fixtures into demo/script.rs and add demo/transcript.rs with AURA_DESKTOP_DEMO_TRANSCRIPT and tests
- [ ] Build aura-desktop and confirm it starts under Xvfb and sway with the CPU renderer
- [ ] Write scripts/ime_check sessions.py for Xvfb, sway, weston probe, dbus, ibus and fcitx5
- [ ] Write steps.py: the scenario with xdotool/wtype keys and import/grim screenshots
- [ ] Write judge.py: transcript, preedit, candidate, wrap and long-preedit checks plus advisory OCR
- [ ] Run the matrix: X11 ibus, X11 fcitx5, sway fcitx5, weston probe, each native and grid
- [ ] Windows: cross-target cargo check and review of winit's Windows IME path
- [ ] Write docs/desktop-native-chat-ime.md with results, screenshots, bugs and Windows gaps; link it from desktop-native-chat.md
- [ ] fmt, clippy -D warnings, tests, file size check, changelog fragment, git_ship
- [ ] Report to COO2 with pass/fail summary and bugs for RUS267

<!-- end of generated header: edit below -->

## Why this check exists

Phase 9b of `docs/desktop-native-chat.md` landed IME support in the native input box. The parts are `shell/window/ime.rs`, which allows an input method and sets the candidate area, and `shell/ime.rs`, which handles preedit, commit, keys taken while composing and the duplicate-commit rule. Phase 10 made the native chat the default. The grid fallback (`AURA_DESKTOP_NATIVE_CHAT=0`) can be removed only after a real input method has been seen to work. RUS267 covers the unit level and owns the input code, so this task does not touch `shell/ime.rs`, `shell/window/ime.rs`, `shell/keys.rs` or `chat/input.rs`. If the run finds bugs, the report describes them for RUS267; this task does not fix them.

Facts that shape the run:

- The machine runs Ubuntu 24.04 with sudo. Xvfb, xdotool, ImageMagick, PIL and xclip are installed. Every input method, compositor and CJK font package can be installed from apt: ibus, ibus-mozc, ibus-libpinyin, fcitx5, fcitx5-mozc, fcitx5-chinese-addons, sway, weston, wtype, grim, fonts-noto-cjk, libxkbcommon-x11-0, dbus-x11, tesseract with jpn and chi_sim, and mingw-w64.
- `aura-desktop --demo` runs a scripted session with no model or store, so the app can start headless. `AURA_DESKTOP_RENDERER=cpu` draws through softbuffer, so no GPU is needed.
- winit 0.30.13 on X11 uses XIM and sends only the top-left of the cursor area, ignoring its size. On Wayland it uses text-input-v3 only. sway 1.9 supports text-input-v3 and input-method-v2, and fcitx5 handles input-method-v2. Weston 13 is expected to lack text-input-v3, so the run will probe for it and record what it finds. The grid chat never allows an input method, because `wants_ime` is false without a hosted input. The baseline is therefore expected to show no IME at all, which is what the doc's section 1 says.
- I can't look at screenshots myself. Every pass or fail has to come from a machine check, and the screenshots are evidence for people reading the doc.

## How a result is judged

**The text oracle (a small Rust change).** In demo mode, a new opt-in variable `AURA_DESKTOP_DEMO_TRANSCRIPT=<path>` appends the text of every sent user message to that file, followed by an ASCII record separator (0x1E). The write uses `tokio::fs` and logs failures with `tracing::warn`. This shows exactly what reached the App after commit, cancel, Backspace or Enter in the middle of a composition, so a leaked key or a doubled commit changes the sent text.

`demo.rs` is already at the 500-line limit. The change therefore moves its four fixture strings (`LISTING`, `DIFF`, `TEST_OUTPUT`, `REPLY`) into `demo/script.rs` and re-exports them, so `shell/snapshot/fixtures.rs` and `shell/bench/scroll.rs` keep their imports. The writer goes in a new `demo/transcript.rs` with unit tests covering two messages that round-trip through a temp file, an unset variable that writes nothing, and a message with a newline and CJK text. The input code is not touched.

**Pixel checks, with no vision needed** (`judge.py`, using PIL and no numpy):

- **Inline preedit:** the diff between the empty-input frame and the preedit frame is not empty and lies inside the input box band at the bottom of the window.
- **Candidate next to the caret:** on X11 the candidate window's geometry comes from `xdotool search` for the ibus or fcitx window class. On Wayland the popup is found as the largest changed region outside the input band. It passes when it sits within about one line height above or below the preedit and its left edge is within 60 px of the preedit. It fails when it sits at the origin, far from the caret or over the composed text.
- **Wrap:** the committed wide-character line spans at least two text rows, using the single-line preedit height as the unit, and no changed pixel passes the input box's right edge.
- **Long preedit near the right edge:** the preedit stays inside the window.
- **OCR (advisory only):** tesseract jpn and chi_sim run on the cropped preedit and commit frames, as a hint that glyphs and not tofu were drawn. OCR never decides a pass or fail.

## The scripted scenario

The same keystrokes run in every session. Keys go in through xdotool (XTEST) on X11 and wtype (virtual-keyboard) on sway, so they pass through the real input method. Mozc gets `active_on_launch` for ibus so it starts in hiragana, and fcitx5 gets a profile with keyboard-us, mozc and pinyin. All of this goes in a throwaway HOME, so the user's own settings are never touched.

1. Start with an empty input and take a screenshot.
2. Switch to Mozc and type `nihon`, then take a screenshot of the inline preedit. Press Space twice and take a screenshot of the candidate window. Press Enter to commit `日本` and take a screenshot.
3. Switch to Pinyin and type `zhongwen`, then take a screenshot of the preedit and candidates. Press Space to commit `中文`.
4. Switch to Mozc, type `kana` and press Escape to cancel. Take a screenshot to show nothing was typed. Press Enter to send. The transcript should be `日本中文`.
5. Commit `日本`, compose `nihon` and press Backspace, which should give the preedit `にほ`. Press Enter, which should commit without sending; check that the transcript is unchanged and take a screenshot. Press Enter again to send. The transcript should be `日本にほ`.
6. Commit `日本語` enough times to wrap at least twice, and take a screenshot of the wrap. Compose a long preedit at the end of the line and take a screenshot. Press Escape, then Enter. The transcript should be the repeated `日本語`.

## Sessions run

| Display | Server | Input method | Engines |
|---|---|---|---|
| X11 | Xvfb (1600x1000 screen, so the candidate window has room below the app) | ibus with XIM | mozc-jp, libpinyin |
| X11 | Xvfb | fcitx5 with XIM | mozc, pinyin |
| Wayland | sway headless (pixman renderer, `WLR_BACKENDS=headless`) | fcitx5 with input-method-v2 | mozc, pinyin |
| Wayland | weston headless | probe only | the run records whether text-input-v3 is offered |

Each session runs twice, once with the native chat and once with `AURA_DESKTOP_NATIVE_CHAT=0`. Screenshots come from `import -window root` on X11 and `grim` on sway. Mutter headless with ibus, the usual GNOME setup, is a stretch goal: it needs keys sent through the RemoteDesktop D-Bus API. The doc will say whether it was done.

## Files

- `repos/aura-harness/scripts/ime_check/run.py` is the entry point. It checks dependencies and prints the apt line, or installs them with `--install`. It builds `aura-desktop` unless given `--no-build`. It runs the matrix, or a subset picked with `--display`, `--im` and `--chat`, and writes `results.json`, `results.md` and the screenshots to `target/ime-check/<time>/`.
- `scripts/ime_check/sessions.py` starts and stops Xvfb or sway, dbus, ibus or fcitx5, and the app.
- `scripts/ime_check/steps.py` holds the scenario above, with key and screenshot backends for X11 and Wayland.
- `scripts/ime_check/judge.py` holds the checks.
- `scripts/ime_check/README.md` explains how to re-run the check, for example after RUS267's fixes land.
- `repos/aura-harness/docs/desktop-native-chat-ime.md` holds the results. It has a pass or fail per check per session for native and grid, the screenshots in `docs/desktop-native-chat-ime/` (cropped and compressed), each bug with its repro steps and screenshot, the Windows section, and a Decisions section.
- `docs/desktop-native-chat.md` gets a link to the results from decision 20 and the phase 10 row.
- A changelog fragment goes in `repos/aura-harness/changelog.d/`, named after the branch.

## Windows

No Windows machine or runner is available. Every CI job runs `ubuntu-latest`, and the push remote only accepts `git_ship`. The doc will cover these three things:

- **A compile check:** `rustup target add x86_64-pc-windows-gnu`, then `cargo check -p aura-desktop --target x86_64-pc-windows-gnu` with mingw-w64. The result is recorded either way.
- **A review of winit 0.30.13's Windows IME path against what the app does and what Linux showed.** `set_ime_allowed` maps to `ImmAssociateContextEx`. `set_ime_cursor_area` becomes a `CFS_EXCLUDE` candidate rectangle, which is better than X11's top-left point. Preedit and commit come from `WM_IME_COMPOSITION` (`GCS_COMPSTR`/`GCS_RESULTSTR`). A key the IME takes arrives as `NamedKey::Process` with no text, which `keys::key_events` ignores.
- **A plain list of what is unverified:** real rendering, candidate placement under scale factors, TSF-only IMEs, Microsoft Pinyin and Korean. The doc also gives a short manual checklist for anyone with a Windows machine.

## Decisions

- The oracle is an opt-in transcript in demo mode, not OCR or the clipboard, because it is exact and touches no input code.
- No Windows CI job is added in this task. It would need Windows language packs and an interactive desktop on the runner. The doc proposes it as a possible follow-up.
- The grid baseline is expected to fail every composition check, because the grid has no IME by design. The doc reports what it actually does, so removing the grid loses nothing IME-wise if that holds.
- Bugs found in the input code are reported to COO2 for RUS267, not fixed here.

## What could go wrong

- XIM needs a UTF-8 locale that Xlib knows. Only `C.utf8` exists, so the script falls back to generating `en_US.UTF-8` if XIM does not connect.
- Focus without a window manager: the script focuses with `xdotool windowfocus --sync` and clicks into the input box if keys do not arrive.
- Mozc's first candidates can differ between versions. The checks then compare against the first candidate the engine reports in the candidate window, and the doc says so.

## Verification

- `cargo fmt --all -- --check`.
- `cargo clippy -p aura-desktop --all-targets -- -D warnings`.
- `cargo test -p aura-desktop demo::`, then the crate's full suite.
- `bash scripts/check_file_size.sh`.
- One full run of the matrix, whose output feeds the doc.
