---
name: Faster graceful shutdown
overview: Measure each step of the desktop app's proper quit, then fix the slow parts. Independent stops will run at the same time, the waits get shorter, trace closing gets cheaper, and a hard time limit means one stuck piece can't hold up quitting. Every save stays atomic and every child process still gets killed.
created_at: 2026-12-04T18:00:37Z
author: 22d67443081155d63c75673bd4f96436648967412c62093c76771a130000e697
model: claude/claude-opus-5-5
machine: aura-rus372-22d6
todos:
- id: measure-tools
  content: Add shutdown step clock (aura-app/src/shutdown.rs) and wire it into loop tail, finish, desktop run_on
  status: pending
- id: perf-test
  content: Add ignored tests/it/shutdown_perf.rs; install libxkbcommon-x11-0; record before numbers (perf test + Xvfb SIGTERM)
  status: pending
- id: trace-close
  content: RunRecorder::close() skips unchanged runs; Traces::close_all_within runs closes in parallel under a deadline
  status: pending
- id: wind-down
  content: 'Move loop tail to event_loop/wind_down.rs: overlap inbox write, turns, merge queue; parallel saves, traces and power build check'
  status: pending
- id: graces
  content: Shorten SHUTDOWN_GRACE, POWER_GRACE, FINISH_GRACE, RUNTIME_TEARDOWN; add SAVE_GRACE
  status: pending
- id: finish
  content: Split SessionTask into session/task.rs; cancel quit first and kill background commands on a blocking task concurrently
  status: pending
- id: quit-limit
  content: Add QuitLimit hard limit; arm it in desktop run_on and aura-cli run_terminal
  status: pending
- id: desktop-intake
  content: Inbox::close() so pump drops the receiver when the window exits; SIGCHLD wake in supervisor
  status: pending
- id: tests
  content: 'Tests: parallel stop + hung piece, QuitLimit, wind_down grace, finish concurrency, trace close skip, pump close, supervisor wait'
  status: pending
- id: after-numbers
  content: Rebuild and record after numbers with the same perf test and Xvfb runs
  status: pending
- id: checks-ship
  content: Update docs/power-menu.md, add changelog fragment, run fmt/clippy/tests/file-size, git_ship
  status: pending
---

# Faster graceful shutdown

Measure each step of the desktop app's proper quit, then fix the slow parts. Independent stops will run at the same time, the waits get shorter, trace closing gets cheaper, and a hard time limit means one stuck piece can't hold up quitting. Every save stays atomic and every child process still gets killed.

## Todos

- [ ] Add shutdown step clock (aura-app/src/shutdown.rs) and wire it into loop tail, finish, desktop run_on
- [ ] Add ignored tests/it/shutdown_perf.rs; install libxkbcommon-x11-0; record before numbers (perf test + Xvfb SIGTERM)
- [ ] RunRecorder::close() skips unchanged runs; Traces::close_all_within runs closes in parallel under a deadline
- [ ] Move loop tail to event_loop/wind_down.rs: overlap inbox write, turns, merge queue; parallel saves, traces and power build check
- [ ] Shorten SHUTDOWN_GRACE, POWER_GRACE, FINISH_GRACE, RUNTIME_TEARDOWN; add SAVE_GRACE
- [ ] Split SessionTask into session/task.rs; cancel quit first and kill background commands on a blocking task concurrently
- [ ] Add QuitLimit hard limit; arm it in desktop run_on and aura-cli run_terminal
- [ ] Inbox::close() so pump drops the receiver when the window exits; SIGCHLD wake in supervisor
- [ ] Tests: parallel stop + hung piece, QuitLimit, wind_down grace, finish concurrency, trace close skip, pump close, supervisor wait
- [ ] Rebuild and record after numbers with the same perf test and Xvfb runs
- [ ] Update docs/power-menu.md, add changelog fragment, run fmt/clippy/tests/file-size, git_ship

<!-- end of generated header: edit below -->

## How quitting works today

Closing the window, Ctrl+C or SIGTERM, and the power menu's Shut down all end up on the same path. `aura_desktop::run_on` (`crates/surface/aura-desktop/src/lib.rs`) calls `SessionTask::finish` (`crates/surface/aura-app/src/session/mod.rs`) and then `threads::stop_runtime`. `finish` does these steps one after another:

- It kills the background commands, one at a time, on the async thread.
- It cancels the quit token and waits up to `FINISH_GRACE` (8 s) for the event loop.
- The loop's tail in `run_event_loop` (`event_loop/mod.rs`) runs `flush_saved` (inbox save), then `shut_down` (turns and merge queue processors, up to `SHUTDOWN_GRACE` 5 s), then `processes.save()`, then `traces.close_all()`.
- Last, `stop_runtime` waits up to `RUNTIME_TEARDOWN` (5 s) for blocking threads.

For a power stop, `POWER_GRACE` (15 s) replaces the turn grace and the build check runs after everything else.

I timed the current binary in a pty with a mock provider. An idle `/quit` and an idle `/shutdown` both finish in under 25 ms, so the time goes to work that is running or open at quit. Reading the code turned up these causes, in the order I expect them to matter:

1. **Trace closing is serial, sync and unbounded.** `Traces::close_all` (`event_loop/trace/mod.rs`) calls `RunRecorder::finish()` once per agent that ran a turn this session, one at a time, on the loop's async task. Each call reloads the whole bundle and rebuilds the run log; the crate's own docs say this "takes seconds for a long one". A run whose turn was cancelled at quit gets rebuilt twice: once by `finish_due`, which `trace::end_turn` spawned on a blocking thread, and once more here. Because the work is sync, the 8 s timeout in `finish` can't stop it. `stop_runtime` then waits up to 5 s more for the `finish_due` threads.
2. **Waits are stacked, not shared.** The worst case is 5 s (turns) + 3 s (finish slack) + 5 s (runtime teardown), plus any sync work. The commit "Quitting always lets go of the database" put the 5 s teardown in place because blocking threads got stuck. Now every quit with such a thread waits the full 5 s.
3. **Steps run in series that don't depend on each other.** The background kills come before the quit token is cancelled. The inbox write comes before the turn cancel. Saving the Processes tab and closing traces come one after the other, and both come before the power stop's build check.
4. **The desktop's intake can block the session after the window closes.** In `shell/window/inbox.rs`, `pump` stops only when a wake fails. If `waking` is already set when the window closes, it fills the inbox and then waits on `room` forever. The command channel then fills up, and every `commands.send().await` in the turns and the loop blocks until its grace runs out. The terminal avoids this by dropping its receiver first.
5. **The supervisor checks its child every 250 ms** (`supervise.rs`), which adds up to 250 ms after the app has exited.

## Phase 1: Measure first

Before changing any behaviour, add the measuring tools and record the "before" numbers on this branch:

- Add a step clock in a new `crates/surface/aura-app/src/shutdown.rs`. It times named steps and writes one `info` line ("Shutdown steps", with each step's ms and the total) plus a `shutdown` record in the swarm journal. Wire it into the loop's tail, `SessionTask::finish` and the desktop's `run_on` / `stop_runtime`, so every real quit from now on shows where its time went.
- Add an ignored load test, `crates/surface/aura-app/tests/it/shutdown_perf.rs`, plus a `mod shutdown_perf;` line in `tests/it/main.rs`. It follows `startup_perf.rs`: a temporary HOME/AURA_HOME, the `mock` provider, N agents with K turns each driven through `UiEvent::UserMessage` so each agent has an open run trace. It then times `task.finish()` and `stop_runtime` and prints a table (`AURA_PERF_AGENTS`, `AURA_PERF_TURNS`). Run it with `cargo test --release -p aura-app --test it shutdown_perf:: -- --ignored --nocapture`.
- Measure the desktop end to end: `sudo apt-get install -y libxkbcommon-x11-0` (the only thing missing to run under the installed `xvfb-run`). Then time SIGTERM to process exit, which is the same path as the close button, for an idle window and after the perf seeding, with `aura desktop --provider mock`.
- Write the before numbers down for the report. If the step clock shows a different main cause than the list above, fix that one first and adjust the steps below.

## Phase 2: Make the slow parts fast

**Trace closing.** In `crates/agent/aura-agent-trace/src/recorder/`, add a `changes` counter, bumped wherever the bundle gains data (`emit`, `on_record`, `add_rewards`, `update_meta`, the title write in `begin_turn`). Also add a `written` mark that `write_up` sets to the count it covered. A new `RunRecorder::close()` does the full write-up only when a write is due or something changed since the last one. Otherwise it does nothing: the per-turn write already holds everything, and `ended_at` is already the last turn's end. `finish()` keeps its current behaviour for its other callers. In the app, a new `event_loop/trace/close.rs` adds `Traces::close_all_within(deadline)`. It drains the live runs, runs each `close()` on its own blocking task, and awaits them all together up to the deadline. `Traces::close` (session reset) uses `close()` too.

**One shared budget, in parallel.** Move the loop's tail out of `run_event_loop` into a new `event_loop/wind_down.rs`:

- Take the inbox snapshot at once, so turns are still saved as under way. Let its write run while the turns and the merge queue processors stop, and always await the write.
- After the turns end, save the Processes tab (on a blocking thread) and close the traces at the same time, within a new `SAVE_GRACE` of 1.5 s.
- For a power stop, also start the build check at that point, after the turns so the source files have settled. Join all three before `Stopped` is sent. `power_stop.rs` keeps its order otherwise.

**Shorter waits.** These go in `event_loop/mod.rs`, `power_stop.rs` and `threads.rs`:

| Constant | Now | New | Why it is safe |
|---|---|---|---|
| `SHUTDOWN_GRACE` | 5 s | 3 s | A cancel settles file writes within 2 s (`WRITE_SETTLE_GRACE`); turns end within ms of a cancel otherwise |
| `POWER_GRACE` | 15 s | 5 s | Same; the dialog still shows turns ending, and Force quit stays available |
| `FINISH_GRACE` | 8 s | `SHUTDOWN_GRACE + SAVE_GRACE + 0.5 s` (5 s) | Every step of the tail is now async and deadline-bound |
| `RUNTIME_TEARDOWN` | 5 s | 1 s | Everything that must be saved is awaited before teardown; what is left on blocking threads is optional |
| `QUIT_LIMIT` (new) | none | 6 s | Hard limit from the window closing to process exit |

**`SessionTask::finish`.** Cancel the quit token first, then kill the background commands on a blocking task while the loop shuts down. Await both: the kill is never cut off, so no command outlives the app. The `stop_background_on_quit` watcher also moves to a blocking task. `session/mod.rs` is 498 lines, so `SessionTask`, `loop_result` and the watcher move to `session/task.rs`, and the existing finish tests move with them.

**Overall limit.** In `shutdown.rs`, `QuitLimit::arm(limit, on_expiry)` starts a thread that waits on a channel with `recv_timeout`. Dropping the guard disarms it. When it fires it writes a `quit_limit` journal record and calls `std::process::exit(0)`. Exit code 0 counts as a quit for the supervisor (`end_of`). The desktop arms it when `shell::run` returns and holds it through `stop_runtime`. `aura-cli`'s `run_terminal` arms it after `drop(app)`. The power stop's build check runs while the window is still open, so the limit never covers it.

**Desktop intake.** Add `Inbox::close()`, which sets a `closed` flag and notifies `room`. `pump` returns as soon as the flag is set, so the receiver is dropped and the session's sends fail fast instead of blocking. `Handler::exiting` calls it. This is a one-line change in `window/mod.rs`, kept small because other members are working on the window.

**Supervisor.** In `wait` in `supervise.rs`, wake on a `SignalKind::child()` stream as well as the poll. Keep `try_wait` as the source of truth and the poll as a fallback.

## What must finish, and how it recovers

- **Inbox and queue save:** always awaited, written atomically.
- **Turns' sessions:** they get `SHUTDOWN_GRACE`. Kernel records sit in RocksDB with its WAL on, so a turn cut short resumes from its last checkpoint on the next start, as Force quit already relies on.
- **Background commands:** their process groups get SIGKILL and are reaped before exit, and this is never cut off.
- **Merge queue runs:** a run that stops within the grace goes back uncharged. Past it, the next start recovers the run and charges one attempt, and `stale_locks` clears any git ref lock it left (same as today).
- **Processes tab, trace files, run logs and summaries:** already written as temp file plus rename, so a cut-off leaves the last complete file.
- **RocksDB:** the WAL is on, so durability needs no close.

## Tests

- In `shutdown.rs`, test the parallel-stop helper with tokio's paused clock. Three pieces of 1 s each finish in about 1 s, not 3 s. A piece that never ends is cut at the deadline and reported by name, and the call returns at the deadline.
- `QuitLimit` fires its callback after the limit and doesn't fire once disarmed. Both checks wait on channels, with no sleeps.
- `wind_down` and `shut_down_within`: one turn that never sends `WorkDone` doesn't push the tail past `SHUTDOWN_GRACE + SAVE_GRACE`, and the inbox write still happens.
- `SessionTask::finish`: a hook whose kill takes 1 s and a loop that takes 1 s finish in about 1 s in total. A hung loop still ends by the new `FINISH_GRACE`.
- `aura-agent-trace`: `close()` on an unchanged run doesn't rewrite the summary (delete the file, call `close()`, and check it isn't recreated). After a new step, it writes again.
- Desktop `pump`: with the inbox full and `waking` set, `close()` ends the pump, and the session's sender sees a closed channel.
- Supervisor: `wait` returns right away for a child (`true`) that exits.

## Checks and landing

Stay on the current branch, `aura/faster-graceful-shutdown-rus372`, which is already fresh off main for this task. From `repos/aura-harness`, run:

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p aura-app -p aura-agent-trace -p aura-desktop -p aura-cli`
- `bash scripts/check_file_size.sh`

Then:

- Update `docs/power-menu.md` with the new graces and the parallel save and check.
- Add `repos/aura-harness/changelog.d/faster-graceful-shutdown-rus372.md`.
- Ship with `git_ship`.
- Report the before and after times from the perf test and the Xvfb runs, the causes named above, and what must finish.

## Decisions

- **Keep the build check on Shut down.** It is the documented point of the power menu. It now starts as soon as the turns have ended, alongside the saves, rather than after them.
- **Keep the new limits** at 3 s for turns, 5 s for a power stop, 1 s for teardown and 6 s overall. They are a single constant each if the user wants them changed.
- **The quit limit exits with code 0**, so the supervisor doesn't restart an app that the user quit.
