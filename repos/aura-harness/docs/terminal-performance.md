# The TERMINAL tab's speed in the desktop window

What the path from a key or a shell's output to the window's pixels
costs, where the time went, and what changed to make the TERMINAL tab
feel like a native terminal. `docs/terminal.md` describes the terminal
itself.

## The path

```mermaid
flowchart LR
    K[key] --> W["window thread<br/>Shell::key_pressed"]
    W -- "write + up to 4 ms for the echo" --> PTY[(PTY / shell)]
    PTY --> R[reader thread] --> P["parser thread<br/>Emulator::feed"]
    P -- "Waker (new)" --> L["winit loop<br/>Wake::Terminal"]
    P -. "before: TerminalUpdate::Changed through<br/>the session's command channel, the<br/>intake pump and the inbox" .-> L
    L --> F["frame: App render (grid)<br/>+ paint (quads)"]
    F --> G["GPU thread, or the CPU<br/>rasterizer without a GPU"]
```

1. **PTY read.** A thread blocks on the PTY with a 64 KiB buffer; no
   polling, no sleeps.
2. **Parsing.** A thread feeds every read already waiting to
   alacritty_terminal's emulator, at most 256 KiB as one change.
3. **Telling the window.** The first change after a frame drew the
   screen tells the window, once until the next frame draws it.
4. **Scheduling the frame.** The window's loop sleeps until it is woken;
   a change asks for a frame, drawn as soon as the last one was shown
   and 0.9 of a refresh has passed since it was drawn.
5. **The frame.** The whole terminal UI is rendered into the cell grid
   (`render`), the grid is painted into quads with a row cache keyed by
   content (`paint`), and the quads go to the GPU thread, or are
   rasterized on the CPU where there is no GPU.

## Measured

All on this 4-core Linux machine (no display, no GPU), in a release-like
build (`cargo test --profile cloud-dev`) unless it says dev. A native
terminal could not run here; the floor is the PTY and the shell
themselves, timed from Python's `pty` with nothing drawn: a key's echo
0.13 ms, `ls -la /usr/lib` to the next prompt 2.4 ms. A native terminal
adds its frame on top, up to one refresh (16.7 ms at 60 Hz).

The benchmarks:

```sh
cargo test --profile cloud-dev -p aura-exec-pty --test it speed:: -- --nocapture
cargo test --profile cloud-dev -p aura-desktop --lib terminal -- --ignored --nocapture --test-threads=1
```

`terminal_timings` draws each change in a window 1320×860, 2560×1440 and
3840×2160 at scale 2; `terminal_loop_timings` runs the window's own loop
(pump, inbox, pacer at 60 Hz) without a window, idle and with a swarm of
30 agents streaming 3,000 commands a second.

### What was slow

| What | Before | After |
|---|---|---|
| A frame waiting for the parser to let go of the screen during `yes \| head -n 1000000` (longest of a run, 3 runs) | 22, 29, 44 ms | 1.4 to 5.9 ms |
| `render` during `yes \| head -n 200000`, p99 (2560×1440 / 3840×2160) | 34 / 29 ms | 6.5 / 2.1 ms |
| A shell's output while the session's command channel is full and the window is behind on it | never drawn (the parser waits on the channel; the test times out after 60 s) | drawn in the next frame |
| `ls -la /usr/lib` from Enter to its last line drawn, through the window's loop, idle (p99 of 5, two runs) | 25.1 / 17.6 ms | 14.1 / 14.1 ms |
| Dev build (`cargo run`), a terminal frame at 2560×1440: `ls` / 100,000 lines mean, p99 | 17.5 ms / 21.9, 35.8 ms | 7.2 ms / 9.1, 21.6 ms |
| Dev build, a whole frame rasterized on the CPU (no GPU) at 3840×2160 | 120 to 134 ms | 14 to 34 ms |

### What was already fast

| What | Number |
|---|---|
| A key's echo parsed, from the write | 0.04 to 0.06 ms median |
| A frame of the terminal (render + paint), 1320×860 | 1 to 3 ms mean |
| A whole frame rasterized on the CPU, release, 3840×2160 | 3.5 to 6.5 ms |
| `yes \| head -n 200000` through the window's loop to the prompt | 73 to 104 ms, a frame every 15 ms throughout |
| A key to the frame showing its echo, through the loop | the pace: 15 ms right after a frame, at once after an idle moment, as at a native terminal's refresh |

The swarm streaming made no measurable difference to the terminal in the
loop at 3,000 commands a second: the inbox keeps up. It mattered only
once the session's channel filled, where the terminal stopped altogether
(row 3 above).

## What changed

- **The shell wakes the window itself.** `aura_exec_pty::Waker`: the
  desktop gives each shell a callback that sends `Wake::Terminal`
  through winit's event loop proxy, called on the parser thread the
  moment the screen changes after a frame drew it. Before, the change
  went as `TerminalUpdate::Changed` through the session's command
  channel (4,096 deep, shared with every agent), the intake thread and
  the inbox, applied 4 ms of commands at a time. That put it behind
  whatever the swarm had queued, blocked the parser (and so the shell's
  output) whenever the channel was full, and delivered it to the tab of
  the session's active agent rather than the tab in front. The terminal
  UI host keeps the channel; it has no other way to be woken.
  (`aura-exec-pty` `Session::set_waker`, `aura-ui-terminal`
  `App::set_terminal_waker` and `App::terminal_changed`, `aura-desktop`
  `shell/pty.rs` and `Wake::Terminal`.)
- **The parser lets a frame in.** It still parses up to 256 KiB as one
  change, but hands the screen to a frame waiting for it after every
  4 KiB (`parking_lot`'s fair `MutexGuard::bump`), so a flood of short
  lines no longer holds a frame up for tens of milliseconds.
  Throughput is unchanged (`yes | head -n 200000` to the prompt in 87 to
  195 ms before, 90 to 130 ms after, six runs each).
- **Dev builds optimize the window.** `[profile.dev.package.aura-desktop]`
  and `aura-exec-pty` build at opt-level 2, as the dependencies do: the
  painter, the CPU rasterizer and the emulator's per-byte work were
  unoptimized in `cargo run`, which made a large window miss frames and
  a CPU-drawn one take over 100 ms a frame. A rebuild of aura-desktop
  takes about 25 s longer.

## What holds it

Every test run:

- `aura-desktop` `shell::window::terminal_tests::a_shells_output_reaches_the_window_past_a_stuck_inbox`:
  the session's channel full and nothing taking it, a shell's output
  still wakes the window and is drawn (fails on the old path).
- `...::a_shells_change_asks_for_a_frame_at_once`: the shell's wake asks
  for a frame at once, drawn as soon as the pace allows; no timer.
- `...::heavy_output_keeps_frames_coming_and_finishes_in_budget`:
  `yes | head -n 200000` through the window's loop within 20 s, no gap
  between frames over 2 s (debug bounds; release takes about 0.1 s with
  15 ms gaps).
- `aura-exec-pty` `speed::a_draw_never_waits_long_behind_a_flood`: no
  frame waits over 250 ms for the parser during a million lines (about
  6 ms in release, 30 to 45 ms before).

## Not yet

- The CPU rasterizer redraws the whole window each frame; a frame drawn
  on the CPU at 3840×2160 takes 3.5 to 6.5 ms in release, plus showing
  it. Rasterizing and presenting only the rows that changed would cut
  that for the terminal.
- A frame renders the whole terminal UI, not just the shell's panel
  (about 1 ms of the frame).
- Measured without a display: the GPU's submit and the compositor's
  share were not timed here. `AURA_DESKTOP_PERF=1` logs the window's
  timings every 5 s on a real one (`show` is the GPU's).
