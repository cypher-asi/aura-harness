# The TERMINAL tab

Each chat's TERMINAL tab is a real terminal: the user's own shell,
interactive, on a pseudo-terminal, emulated as xterm does and drawn cell
by cell in the chat panel, in the desktop window and in the terminal UI
alike. vim and nvim, less, man, htop and top, git's pager, `clear` and
`reset`, tab completion, job control (Ctrl-Z, `fg`) and Ctrl-C, Ctrl-D
and Ctrl-L all work as in any terminal.

A cloud agent's chat has no shell here: its tab still runs one line at a
time on the agent's machine (`aura-app`'s `event_loop/user_terminal/machine.rs`).

## Using it

- `$` on an empty input line, or a click on TERMINAL, opens it. The
  first time, the chat's shell starts in the folder the terminal was in
  (the chat's project folder or worktree, or where it last `cd`ed).
- Every key goes to the shell while it shows, Esc, Tab, Ctrl-C and
  Ctrl-D included. **Ctrl+`** (or a click on CHAT) goes back to the
  chat; the dock's Alt+Shift shortcuts and the window's own (Ctrl+Tab,
  zoom) work as anywhere.
- **Ctrl+Shift+V**, Cmd+V or Shift+Insert pastes, bracketed when the
  program asked for it (`?2004`), with line breaks sent as Enter.
  Ctrl+V alone is the program's (vim's block selection).
- The wheel scrolls back through the shell's history (10 000 rows). A
  full-screen program that asked for the pointer (vim with `mouse=a`,
  htop) gets it instead, in SGR, UTF-8 or X10 encoding; on the alternate
  screen without that, the wheel sends ↑/↓ (xterm's alternate scroll).
  Shift with the pointer keeps it the app's.
- The panel's size is the terminal's: resizing the window or the panel
  resizes the PTY, and the program gets SIGWINCH.
- When the shell exits, its last screen stays with a note; Enter starts a
  new one. Switching chats leaves each shell running; one ends when its
  chat's folder moves or the app closes (it gets SIGHUP, as when a
  terminal window closes).

## How it is built

```mermaid
flowchart LR
    UI["aura-ui-terminal App<br/>(desktop + TUI)"] -- "keys, paste, pointer,<br/>resize (direct)" --> S["aura-exec-pty Session"]
    S -- "writer thread" --> PTY[(PTY / shell)]
    PTY -- "reader thread" --> P["parser thread<br/>Emulator (alacritty_terminal)"]
    P -- "TerminalUpdate::Changed<br/>(once until drawn)" --> UI
    UI -- "Session::render → Snapshot" --> P
    EL["aura-app event loop<br/>Terminals::open_live"] -- "TerminalUpdate::Attach" --> UI
    UI -- "TerminalRequest::Open" --> EL
    P -- "OSC 7 folder" --> EL
```

- **`aura-exec-pty`** (`crates/exec/aura-exec-pty`) holds the terminal.
  `Emulator` is the screen: alacritty_terminal's grid and parser, plus an
  OSC 7 scanner, answers to the program's queries (DA, DSR, OSC 10/11
  colors, size) and synchronized updates (`?2026`). `Session` runs the
  shell on a portable-pty PTY with `TERM=xterm-256color`,
  `COLORTERM=truecolor`, and three threads: the reader blocks on the PTY,
  the parser feeds every read already waiting to the emulator as one
  change (at most 256 KiB at a time, handing the screen to a waiting
  frame every 4 KiB), and the writer writes keys and
  answers in order, so nothing blocks the UI. `Snapshot` is what the UI
  draws: the visible cells with colors resolved, the cursor and the
  modes, in the crate's own types.
- **The folder.** bash and zsh start with a small rc file of the
  session's own that reads the user's and then reports the folder after
  each command (OSC 7): bash with `--rcfile`, zsh through `ZDOTDIR`, as
  VS Code's terminal does. The new folder reaches the app the moment the
  prompt is drawn, not by polling, and is kept for the next start of the
  app. The prompt itself is the shell's own, drawn by the shell.
- **`aura-ui`** carries `UiEvent::Terminal(TerminalRequest::Open)` and
  `UiCommand::Terminal(TerminalUpdate)`; the event loop hands the UI the
  `Session` itself, so keys and output never pass through it.
- **`aura-app`** (`event_loop/user_terminal/live/`) starts and keeps one
  shell per chat on this computer (`Terminals::open_live`).
- **`aura-ui-terminal`** (`app/pty/`, `renderer/chat_panel/pty.rs`)
  encodes keys and the pointer as xterm does, routes paste, and draws the
  snapshot. The hosts (`terminal/mod.rs`, `aura-desktop`'s
  `shell/keys.rs`) let Ctrl-C and Ctrl-D through to the shell while it
  takes the keys (`App::terminal_takes_keys`).

### Why it is fast

- PTY reads and parsing never run on the UI thread.
- Output is coalesced: the UI is told once that the screen changed, and
  not again until a frame drew it; a shell off screen costs the UI
  nothing. However much a program prints, the UI draws at most once per
  frame of the display.
- In the desktop window the shell tells the window itself
  (`aura_exec_pty::Waker`), straight to its event loop, instead of
  through the session's command channel, where it would wait behind the
  agents' commands.
- The parser hands the screen to a frame waiting for it every 4 KiB of
  output, so a flood never holds a frame up for long.
- A frame copies only the visible cells out of the emulator. The host
  then sends only what changed: ratatui's diff in a terminal, the row
  cache on the desktop.
- A key waits up to 4 ms for its echo before the frame that shows it, so
  the key and its echo land in the same frame instead of one frame
  apart.

`docs/terminal-performance.md` has the whole path from a key to the
window's pixels, timed, and what each change bought.

### Measured

`cargo test -p aura-exec-pty --test it speed:: -- --nocapture` (add
`--release` for the second number), on a 4-core Linux machine. The line
mode's numbers were measured the same way on `run_user_command`, the
core of the old tab, in a debug build, before the event loop's and the
chat's own costs on top.

| | Before (a line at a time) | After (live shell), debug / release |
|---|---|---|
| Key to echo on screen | none: keys went to the app's input box; Enter ran the line in a new `sh -c`, 14.7 ms median for `echo hi` | 0.31 / 0.04 ms median of 20 keys |
| `cd` to the new folder | 14 ms, read back from a file after the line's shell exited | with the prompt itself (OSC 7) |
| `yes \| head -n 200000` | 138 ms, showing only the last 8 KiB | 104 / 86 ms to the prompt, every line through the emulator |
| Emulator, 200 000 short lines | n/a | 94 / 45 ms (2.1 / 4.4 M lines/s) |
| Emulator, 20 000 colored 120-column lines | n/a | 16 / 42 MB/s |

## Decisions

- **alacritty_terminal for the emulation** (0.26, Apache-2.0), not
  hand-rolled code or `vt100`: it is the emulator of Alacritty and Zed,
  covers xterm's sequences (scroll regions, the alternate screen, SGR in
  16, 256 and 24-bit color, mouse and bracketed-paste modes, kitty
  keyboard flags, synchronized updates) and is well maintained. Its
  default `serde` feature is off.
- **portable-pty for the PTY**, not alacritty's own tty and event loop:
  it is already the repo's PTY layer (ConPTY on Windows), and reading the
  raw bytes ourselves lets the OSC 7 folder be seen, which
  alacritty_terminal ignores.
- **The agent no longer sees what is typed in a local terminal.** A real
  shell has no line boundaries to record; the line-at-a-time terminal
  copied each line and its output into the agent's context. Cloud
  terminals still do.

## Not yet

- The kitty keyboard protocol is not spoken: keys go out in xterm's
  legacy encoding (with modifiers), which every program reads.
- OSC 52 (a program copying to the clipboard) is kept by the emulator but
  not yet put on the system clipboard; OSC 52 reads are refused.
- Selecting text in the shell's screen with the pointer. In the terminal
  UI, Shift with the pointer selects with the host terminal's own
  selection.
- A cloud agent's tab is still a line at a time.
- In the desktop window an input method (CJK composition) has no box to
  compose in over the shell; what it commits is typed into the shell.
- The agent no longer gets a copy of what is typed in a local terminal
  (see Decisions).
