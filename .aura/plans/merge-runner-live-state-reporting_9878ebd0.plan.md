---
name: Merge runner live state reporting
overview: The runner sends a heartbeat during each run that carries the check's process facts (alive, CPU, crates compiled, tests finished, tests running and for how long). The hub turns quiet into talking, working, idle or dead, and bases stuck on that state.
created_at: 2026-12-07T18:33:36Z
author: de95f604e504361056cfdbbba95782d996dd0510721661c53952c359eacf0f47
model: claude/claude-opus-5-5
machine: aura-rus661-de95
todos:
- id: runner
  content: 'Runner: pulse types, heartbeat, /proc sampling, check watch, parser counters'
  status: pending
- id: ui
  content: 'aura-ui: PulseView, RunState, quiet_at state and stuck rules, labels'
  status: pending
- id: app
  content: 'aura-app: map pulses, queue_status fields, stuck line, renderer'
  status: pending
- id: tests
  content: Tests for working, idle, dead (process and runner), docs and changelog
  status: pending
- id: ship
  content: fmt, clippy, tests, size check, ship
  status: pending
---

# Merge runner live state reporting

The runner sends a heartbeat during each run that carries the check's process facts (alive, CPU, crates compiled, tests finished, tests running and for how long). The hub turns quiet into talking, working, idle or dead, and bases stuck on that state.

## Todos

- [ ] Runner: pulse types, heartbeat, /proc sampling, check watch, parser counters
- [ ] aura-ui: PulseView, RunState, quiet_at state and stuck rules, labels
- [ ] aura-app: map pulses, queue_status fields, stuck line, renderer
- [ ] Tests for working, idle, dead (process and runner), docs and changelog
- [ ] fmt, clippy, tests, size check, ship

<!-- end of generated header: edit below -->

## Runner side (aura-exec-merge-queue)

- Split `live.rs` (497 lines) by moving the event types into `live/event.rs`, then add `LiveKind::Pulse(Pulse)` in `live/pulse.rs`. The event is not kept: the feed holds only the latest one for each entry, the same way it holds status and the test count.
- `Feed::begin` starts a heartbeat task and `Feed::end` stops it. Every 15 s the task sends a pulse. While a check runs, the pulse also carries the check's command and its process group, read from `/proc` on Linux: whether it is alive, its process count, its CPU seconds, how long it has been idle (no CPU and no new crate or test), the command running now (the top cargo), crates compiled, tests finished, and the running tests with their ages. Running tests come from nextest's per-test processes, libtest's test binaries, and libtest's slow-test lines.
- `followed_check` registers a `CheckWatch`. `run_check_on` fills in the group id, and `LogTail`'s parser updates the counters.

## Hub and UI side

- `aura-ui`: add `PulseView` and `LiveUpdate::Pulse`. A pulse does not count as `heard`. Add `RunState`, which is talking, quiet (no heartbeat to tell), working, idle or dead. `quiet_at` carries that state, and stuck is: working never, idle after 5 idle minutes, dead at once, quiet after 10 minutes (unchanged).
- `aura-app`: map pulses into views. Add `state`, `state_said`, `heartbeat_at` and `check` to `queue_status`'s `testing.live`. The MERGE RUNNER stuck line and the QUEUE detail use the state's label.

## Decisions

- When no pulse has arrived (an older runner), the run falls back to today's silence rule.
- If a pulse is late by more than 3 intervals (at least 60 s), the run is dead with "no heartbeat".
- An alive but idle process counts as stuck after 5 minutes of no CPU and no progress.
