# Investigate a desktop stall

By default there is no sampler or export. To opt in, create a private local directory and launch the desktop with `AURA_DESKTOP_STALL_DIR` set to its absolute path. After a stall, create or touch `just-stalled` inside it while Aura is running. Leave the app running for at least 15 seconds after the marker is detected and the last slow interval (detection can itself take 15 seconds). Look for `desktop-stalls.txt`. Move the output before another export; existing files are never replaced. Restart without the variable to disable. Nothing is uploaded.

The window records scalar timings without waiting for the worker. A contended update can be missed. Sampling is nominally every two seconds during commands, input and captures and every 15 seconds when settled. A timing over 100 ms or a marker starts a capture; consecutive stalls extend it. Only a marker requests disk output. The latest three completed two-minute windows fit in a bounded in-memory ring. A sustained stall can push the beginning out of the window. No typed text, arguments, file paths, project IDs or agent names are recorded.

Read each row as elapsed milliseconds since recorder startup, interval maxima in microseconds, frame and command counts and peak commands left in the current batch (not the whole upstream queue). `late_us` measures overdue requested wakes, excluding gaps of ten seconds or more. `input_ack_us` measures the oldest pending key, composition, button or wheel event associated with a changed frame up to renderer completion, not physical scanout or OS input queue time. `dispatch_us`, `drain_us`, `render_us`, `paint_us` and `show_us` separate event handling, applying commands, layout, painting and renderer work. Zero maxima can mean no event. Visibility and GPU flags reflect the latest observed state.

Linux host CPU and available RAM percentages, swapped-in pages and IO pressure (some stall time, not device service time) cover the machine, **not** just Aura. CPU ticks, RSS in KiB and physical read/write byte deltas marked desktop cover this process alone. Counters start unknown (`None`); unavailable metrics stay unknown. Neither children nor remote hosts are included in desktop counters. There is no clock, power, private memory or volume reserve measurement here. Do not infer the cause of the earlier 400 MHz observation from a busy interval.

`shadow` is observation only. Three corroborated high samples suggest Reduce; two consecutive severe delays suggest Hold. Recovery steps back after each 30 healthy seconds. No check is started, held, retried or killed by this recorder. Do not enable enforcement from this data alone.

## Execution boundaries

At base `1adb55a96`, `aura-exec-tools` applies a per-command Cargo default on normal and PTY launches. It isn't a tree-wide budget. Local pre-ship and queue checks have a separate spawn path; tests and linkers may fan out further. Unix process groups help cancellation; direct-child Windows cancellation does not prove a tree drained. User terminals remain unmanaged. Remote compilers and runner checks consume resources on their executing host, even though their events reach this window. Stopping a runner can return checks to the laptop.

There was no RUS1020 admission API or RUS1021 usage interface on that base. Integrate there before enabling any manual or automatic holds, not by pausing the queue. Require ownership, pipe and descendant accounting, pre-claim waits outside timeouts, durable restart and hand-back tests, low-space and critical-memory signals, independent manual resume and a calibrated host baseline first.

## Reproduction and limits

From `repos/aura-harness`, run `cargo test -p aura-desktop --lib -- --ignored --nocapture native_chat_stream_timings`. For a separate scheduling probe, compile `rustc scripts/desktop_probe.rs -o /tmp/probe` and run `/tmp/probe 10` alongside the benchmark. This measures sleep overshoot, not CPU utilization.

Five warm before/after pairs on the headless build VM, unoptimized test profile, 2,000 lines in 48-character chunks, 2,079 frames each. Median of per-run percentiles, maximum across all runs:

| ms | p50 | p95 | p99 | worst |
|---|---:|---:|---:|---:|
| Chunk to frame before | 4.178 | 5.432 | 6.283 | 16.236 |
| Chunk to frame after | 4.131 | 5.558 | 5.913 | 14.269 |
| Probe before | 0.082 | 0.118 | 0.136 | 2.211 |
| Probe after | 0.087 | 0.125 | 0.146 | 8.174 |

No >100 ms gaps. Layout counts stayed at 5,950. This fixture bypasses the window, so it checks for regressions, not a visible speedup. The Linux sampler averaged 98 microseconds per read over 100 reads here. A deterministic occlusion test verifies no hidden frame requests across 100 deltas and a single reveal request with intact text.

Release gates remain open: compare diagnostics off/on in five matched release pairs on the laptop, including visible and covered idle, cloud streams, actual input and presentation, local checks and recovery. Keep cold/warm caches, renderer and power state separate. Require <0.5 core percentage point, <8 MiB RSS and <1 ms input p95 diagnostic overhead. Check normal and throttled sessions separately. The VM cannot validate those gates or establish a cause for a laptop slowdown.
