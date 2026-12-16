### The TERMINAL tab keeps up with its shell in the desktop window

##### Fixed

- A shell's output reaches the desktop window's next frame directly: the
  shell wakes the window itself instead of sending its change through
  the session's command channel, where it waited behind the agents'
  commands, went to the active agent's tab rather than the one in
  front, and stopped the shell's output altogether while the channel
  was full.
- A flood of output (`yes`, `cat` of a big file) no longer holds a frame
  up: the parser hands the screen to a waiting frame every 4 KiB. The
  longest wait during a million lines fell from 22 to 44 ms to under
  6 ms.
- `cargo run` builds the desktop window and the terminal emulator
  optimized (opt-level 2): a terminal frame of a 2560×1440 window takes
  7 ms instead of 18 ms, and one drawn on the CPU at 3840×2160 14 to
  34 ms instead of over 120 ms.

See `docs/terminal-performance.md` for the numbers and the tests that
hold them.
