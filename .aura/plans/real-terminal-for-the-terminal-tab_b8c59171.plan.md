---
name: Real terminal for the TERMINAL tab
overview: Replace the line-at-a-time TERMINAL tab (each line a fresh `sh -c` with stdin closed, output captured as text) with a persistent interactive shell on a real PTY, emulated by alacritty_terminal and drawn cell by cell in both the desktop and the terminal UI.
created_at: 2026-12-09T06:40:49Z
author: c815c1e1de1e97c7100e8e83e4f873c45b7074020bcf29411b22d3af013a0755
model: claude/claude-opus-5-5
machine: aura-rus767-c815
todos:
- id: crate
  content: 'aura-exec-pty crate: Emulator, Snapshot, OSC 7, Session (PTY, threads, resize, integration), tests in tests/it'
  status: pending
- id: events
  content: 'aura-ui: terminal request/update types on UiEvent/UiCommand'
  status: pending
- id: app
  content: 'aura-app: live sessions in Terminals, open/attach/unavailable, cwd persistence, shutdown'
  status: pending
- id: ui
  content: 'aura-ui-terminal: render grid, key/mouse/paste encoding, resize, routing; desktop+TUI Ctrl-C/D pass-through'
  status: pending
- id: perf
  content: Measure before/after latency and throughput; docs, changelog, hakari, clippy, tests; ship
  status: pending
---

# Real terminal for the TERMINAL tab

Replace the line-at-a-time TERMINAL tab (each line a fresh `sh -c` with stdin closed, output captured as text) with a persistent interactive shell on a real PTY, emulated by alacritty_terminal and drawn cell by cell in both the desktop and the terminal UI.

## Todos

- [ ] aura-exec-pty crate: Emulator, Snapshot, OSC 7, Session (PTY, threads, resize, integration), tests in tests/it
- [ ] aura-ui: terminal request/update types on UiEvent/UiCommand
- [ ] aura-app: live sessions in Terminals, open/attach/unavailable, cwd persistence, shutdown
- [ ] aura-ui-terminal: render grid, key/mouse/paste encoding, resize, routing; desktop+TUI Ctrl-C/D pass-through
- [ ] Measure before/after latency and throughput; docs, changelog, hakari, clippy, tests; ship

<!-- end of generated header: edit below -->

## Why it fails today

`aura-exec-tools::run_user_command` runs each typed line as a new `sh -c` in a pseudo-terminal, writes `^D` to stdin at once, sets `PAGER=cat`, fixes the height at 50 rows, and returns the captured bytes once the line ends. The UI then shows that text as a chat line. So nothing interactive can read keys (vim, less, htop, tab completion), escape sequences are never emulated (`clear`, alternate screen, cursor addressing), the app eats Ctrl-C/Ctrl-D (they quit or cancel), and `cd` only shows after the shell exits and the cwd/env temp files are read back.

## Design

- New crate `crates/exec/aura-exec-pty`: `Emulator` (alacritty_terminal `Term` + vte `Processor`, OSC 7 scanner, answers DA/DSR/OSC 10/11 queries) and `Session` (the user's `$SHELL -i` on a portable-pty PTY, `TERM=xterm-256color`, `COLORTERM=truecolor`, shell integration that emits OSC 7 for bash and zsh). A reader thread feeds a parser thread that drains every queued chunk under one lock (bounded), then notifies the UI once; a hidden terminal costs no UI work. `Snapshot` is a render-neutral copy of the visible grid (colors resolved, inverse applied), the cursor and the modes.
- `aura-ui`: `UiEvent::Terminal(TerminalRequest::Open{agent, cols, rows})` and `UiCommand::Terminal(TerminalUpdate::{Attach, Unavailable, Changed})`.
- `aura-app`: `Terminals` keeps a live `Session` per local agent; opens it in the folder the terminal is in, persists the OSC 7 folder for restarts, kills sessions on shutdown. Cloud agents keep the line mode.
- `aura-ui-terminal`: when TERMINAL shows a local agent, the grid is drawn into the panel body; keys are encoded xterm-style (app cursor, modifiers, F-keys, Alt as ESC prefix) and go straight to the PTY; paste is bracketed when asked; mouse is reported in SGR/X10 when the program asks, else the wheel scrolls back (or sends arrows on the alternate screen); the panel size resizes the PTY (SIGWINCH). Ctrl-C/Ctrl-D reach the shell in both hosts. Ctrl+` (or a click on CHAT) leaves the tab.

## Speed

PTY reads never touch the UI thread; output is parsed off-thread and coalesced into one `Changed` per frame; the frame copies only the visible cells; the TUI backend and the desktop RowCache redraw only rows that changed. Measured with tests in `tests/it` (echo round trip, `yes | head -n 200000` throughput) before (line mode) and after.

## Decisions

- alacritty_terminal 0.26 (Apache-2.0, used by Alacritty and Zed) over hand-rolled or vt100: full xterm emulation including scroll regions, alternate screen, SGR truecolor, mouse and bracketed-paste modes, and damage tracking.
- Keep portable-pty (already the repo's PTY layer, ConPTY on Windows) instead of alacritty's tty/event loop, so OSC 7 can be seen on the raw bytes.
- The agent no longer gets a copy of each typed line's output in its context for local terminals (lines aren't delimited in a real shell); cloud terminals keep that.
