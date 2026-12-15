# IME check: real input methods in the desktop chat input

`run.py` types Japanese and Chinese into `aura-desktop --demo` through
real input methods on Linux, takes screenshots and decides pass or fail
for each check without anyone looking at them. The results of the last
full run, with screenshots, are in
[`docs/desktop-native-chat-ime.md`](../../docs/desktop-native-chat-ime.md).

## What it runs

| Display | Server | Input method | Engines |
|---|---|---|---|
| X11 | Xvfb, 1600x1000 | ibus over XIM | Mozc (`mozc-jp`), Intelligent Pinyin (`libpinyin`) |
| X11 | Xvfb | fcitx5 over XIM, on-the-spot (the app draws the preedit) | `mozc`, `pinyin` |
| X11 | Xvfb | fcitx5 over XIM, its default (fcitx5 draws the preedit in its own window) | `mozc`, `pinyin` |
| Wayland | sway headless (pixman) | fcitx5 over input-method-v2; the app speaks text-input-v3 | `mozc`, `pinyin` |

Each runs twice: the native chat panel, and the grid chat
(`AURA_DESKTOP_NATIVE_CHAT=0`) as the baseline. A full run also starts
headless weston and records which text-input protocols it offers.

Every session runs in a throwaway HOME, XDG_RUNTIME_DIR and session bus
under the results folder; your own input method settings are not read
or changed. The app draws on the CPU (`AURA_DESKTOP_RENDERER=cpu`), so
no GPU is needed.

## The scenario

`steps.py::run_scenario`, the same keys in every session (xdotool on
X11, wtype on Wayland):

1. Mozc: `nihon`, Space, Space (candidate list), Up, Enter: commits 日本.
2. Pinyin: `zhongwen`, Space: commits 中文.
3. Mozc: `kana`, Escape (cancel), Enter: sends `日本中文`.
4. Mozc: `nihon`, Backspace (preedit にほ), Enter (commits, sends
   nothing), Enter: sends `にほ`.
5. Mozc: `nihongo` x10 then Enter, five times (200 wide characters,
   committed unconverted), then `nihongo` x6 left composing at the end,
   Escape, Enter: sends the 200 characters.

## How it decides

- **What was sent:** with `AURA_DESKTOP_DEMO_TRANSCRIPT=<file>` the demo
  session appends every message it is sent to the file (each ended by
  0x1E). The three messages must be exactly as above, so a leaked key,
  a doubled commit or a lost composition fails.
- **Inline preedit:** the native input shades the text being composed;
  each composing moment's input box is compared with the frame before
  the composition, and the shade's color must be the most common change
  (`judge.py::chip`).
- **Candidate window:** on X11 the input method's windows are found with
  xdotool and must sit just above or below the text row without
  covering it. On Wayland sway 1.9 draws no input method popups, so the
  app's `set_cursor_rectangle` requests (from `WAYLAND_DEBUG=client`)
  must lie on the text row instead.
- **Wrap:** the committed line takes at least three rows inside the
  input box and no text passes its right edge.
- OCR (tesseract) of the shade is added to the details as a hint only.

## Running it

```sh
cd repos/aura-harness
python3 scripts/ime_check/run.py --install   # once: apt packages, en_US.UTF-8
python3 scripts/ime_check/run.py              # builds aura-desktop (release), runs all cells
python3 scripts/ime_check/run.py --no-build --display x11 --im ibus --chat native
python3 scripts/ime_check/run.py --winit-probe   # also the same keys into a bare winit window
python3 scripts/ime_check/run.py --rejudge target/ime-check/<run>   # after changing judge.py
```

Results go to `target/ime-check/<time>/`: `results.md`, `results.json`,
and per cell `shots/*.png`, `transcript.txt`, `recording.json` and the
logs of every process (`app.log` holds the Wayland protocol on sway).

`--winit-probe` builds `winit_probe/` (a winit 0.30.13 window that logs
every input method event, outside the workspace) and runs the same keys
into it. A failure the probe shares comes from winit or the input
method; one only the app shows is the app's.

A full run takes about 20 minutes on 4 cores. It is a real-time
scenario with fixed waits (`steps.py`, `SETTLE_SECONDS` and
`TURN_SECONDS`); on a slower machine raise them.

Two variables change a run: `IME_CHECK_SCREEN=1600x860` sets the X11
screen's size (for instance to leave the input method little room under
the input), and `IME_CHECK_RUST_LOG='aura_desktop::shell=debug'` makes
the app log each input method event's kind and length (never its text)
into `app.log`.
