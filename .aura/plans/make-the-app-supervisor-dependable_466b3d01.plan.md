---
name: Make the app supervisor dependable
overview: Give the desktop app's supervisor its own way to tell if the app is alive, beyond waiting for it to exit. It will end a hung app within set deadlines, never bring back an app the user quit, and stop depending on the terminal it was started from. The panel will show whether the supervisor is really running, and its Recent list will read across log rollovers. Each gap gets a deterministic test, using real child processes where it matters.
created_at: 2026-12-05T04:13:34Z
author: fa2261ccf5197e59a9f02f2745ba73686a38cd991de09dc05da607c342abc271
model: claude/claude-opus-5-5
machine: aura-rus446-fa22
todos:
- id: branch
  content: git_start_task for the supervisor work; note the branch suffix for the changelog
  status: pending
- id: contract
  content: 'Add aura-app app_log/supervision module: run folder, AppBeat/Phase/SupervisorStatus, atomic JSON, start_ticks, limits, supervisor.jsonl journal + tests'
  status: pending
- id: watchdog
  content: Watchdog writes beats, froze phase, quitting(restart) hook, no freeze restart while quitting, quit-overdue self-kill, pure decide() + tests; call quitting() in desktop run_on and cli runner; starting beat in run_window
  status: pending
- id: supervisor-split
  content: Split aura-desktop supervise.rs into a module dir with Limits, ChildSpec, Ending-based end_of, pure health(); keep existing tests passing
  status: pending
- id: supervisor-checks
  content: 'Supervisor run loop: status file, beat checks, SIGKILL on Frozen/QuitOverdue/ExitHung, unkillable record, run dir cleanup, journal via supervision'
  status: pending
- id: terminal
  content: Ignore SIGHUP, child in own process group, stdin null, bounded stdout/stderr relay threads + tests
  status: pending
- id: process-tests
  content: 'Process tests with real sh children: SIGSEGV restart, frozen-alive restart, hung quit not restarted, froze-exit hang restarted'
  status: pending
- id: takeover
  content: 'Linux relaunch takeover: bounded wait for quitting/froze predecessor, kill orphans, clean dead run dirs; pure verdict + real-process test'
  status: pending
- id: panel
  content: Panel Liveness (getppid, status seq staleness), instance state/title/error mapping, 10 s supervisor watch task, Recent across supervisor.jsonl rollovers + tests
  status: pending
- id: docs
  content: Write docs/app-supervisor.md with analysis and decisions; update swarm-journal, programmed-agents, running docs; add changelog fragment
  status: pending
- id: verify-ship
  content: Run fmt, clippy -D warnings, aura-app and aura-desktop tests, file-size check; git_ship
  status: pending
---

# Make the app supervisor dependable

Give the desktop app's supervisor its own way to tell if the app is alive, beyond waiting for it to exit. It will end a hung app within set deadlines, never bring back an app the user quit, and stop depending on the terminal it was started from. The panel will show whether the supervisor is really running, and its Recent list will read across log rollovers. Each gap gets a deterministic test, using real child processes where it matters.

## Todos

- [ ] git_start_task for the supervisor work; note the branch suffix for the changelog
- [ ] Add aura-app app_log/supervision module: run folder, AppBeat/Phase/SupervisorStatus, atomic JSON, start_ticks, limits, supervisor.jsonl journal + tests
- [ ] Watchdog writes beats, froze phase, quitting(restart) hook, no freeze restart while quitting, quit-overdue self-kill, pure decide() + tests; call quitting() in desktop run_on and cli runner; starting beat in run_window
- [ ] Split aura-desktop supervise.rs into a module dir with Limits, ChildSpec, Ending-based end_of, pure health(); keep existing tests passing
- [ ] Supervisor run loop: status file, beat checks, SIGKILL on Frozen/QuitOverdue/ExitHung, unkillable record, run dir cleanup, journal via supervision
- [ ] Ignore SIGHUP, child in own process group, stdin null, bounded stdout/stderr relay threads + tests
- [ ] Process tests with real sh children: SIGSEGV restart, frozen-alive restart, hung quit not restarted, froze-exit hang restarted
- [ ] Linux relaunch takeover: bounded wait for quitting/froze predecessor, kill orphans, clean dead run dirs; pure verdict + real-process test
- [ ] Panel Liveness (getppid, status seq staleness), instance state/title/error mapping, 10 s supervisor watch task, Recent across supervisor.jsonl rollovers + tests
- [ ] Write docs/app-supervisor.md with analysis and decisions; update swarm-journal, programmed-agents, running docs; add changelog fragment
- [ ] Run fmt, clippy -D warnings, aura-app and aura-desktop tests, file-size check; git_ship

<!-- end of generated header: edit below -->

## What the audit actually saw

Today the supervisor (`crates/surface/aura-desktop/src/supervise.rs`) only waits for its child to exit. Freeze detection lives entirely inside the app: the watchdog thread in `crates/surface/aura-app/src/app_log/watchdog.rs` notices a stuck event loop or runtime. After `RESTART_AFTER` (5 min) it writes `stall_restart` and calls `std::process::exit(75)`, with a SIGKILL thread 10 s later as a backstop. The supervisor sees exit code 75 and starts the app again.

**The 301 s restart was that in-app watchdog.** The 5 min limit, checked on its 5 s tick, gives 300 to 305 s. So gap 2 does not contradict it: freezes of a running app were caught, but only from inside the app.

The 20-minute shutdown hang is the case where nothing outside the app was watching. During a quit, the app's threads are already going away. Three things can stop the in-app watchdog from ending the process:
- Rust's `exit` parks a second thread that calls `exit` forever, so the watchdog's own `exit(75)` can't run while the main thread or the `QuitLimit` thread is already stuck in `exit`.
- A thread in uninterruptible kernel sleep (GPU driver or disk) makes the process ignore even SIGKILL until that sleep ends.
- Once `exit_group` has begun, the watchdog thread itself is gone.

The supervisor could not tell any of this apart from a healthy app. Relaunches were refused because the hung process still held the data directory's RocksDB lock, so every new child failed at once ("it ended as it started").

The fix does not depend on which of these happened. The supervisor gets its own liveness check and its own deadlines. When it ends an app, it records the process state and each thread's `wchan`, so the next occurrence names its cause. These findings go in the new doc.

## The shared contract: a run folder per supervisor

A new module `aura-app/src/app_log/supervision/` holds what both processes share. Each supervisor owns `AURA_HOME/run/supervisor-<pid>/`. It passes the folder and its pid to the child in `AURA_SUPERVISOR_RUN_DIR` and `AURA_SUPERVISOR_PID`. The folder holds two small JSON files, each written atomically (temp file, then rename):

- `app.json`, the app's beat, written by the child. Fields: `pid`, `start_ticks` (Linux `/proc/self/stat` field 22, so a reused pid can't be mistaken for the app), `seq` (goes up with every write), `stuck_ms` (how long the watchdog sees the app stuck, 0 when healthy), `phase` and `phase_ms` (how long the app has been in that phase).
  - The phases are `starting`, `running`, `quitting`, `restarting` and `froze`.
- `supervisor.json`, the supervisor's status. Fields: `pid`, `started_ms`, `seq`, `child_pid` and `restarts`. The supervisor rewrites it on every check.

Neither side compares wall clocks between processes. Each reader notes, on its own monotonic `Instant`, when it last saw `seq` change, and adds the `stuck_ms` or `phase_ms` it saw then. This means a laptop waking from sleep is not mistaken for a freeze, and a dead writer shows up because its `seq` stops changing.

The limits live in one place as constants:

| Limit | Value | Meaning |
|---|---|---|
| `FREEZE_LIMIT` | 5 min | Longest the app may go without moving before it is ended and started again |
| in-app restart | `FREEZE_LIMIT` − 30 s | The watchdog acts first, so its thread dump and exit 75 usually win |
| in-app quit overdue | 30 s | A quit still running this long makes the app SIGKILL itself |
| supervisor `quit_deadline` | 40 s | Backstop for a quit or restart that hangs |
| supervisor `froze_grace` | 30 s | Backstop for the watchdog's own exit hanging |
| `kill_wait` | 10 s | After a SIGKILL, past this the app is recorded `app_unkillable` |

The supervisor's journal records go to the swarm journal as before. They also go to a new small journal of their own, `logs/supervisor.jsonl`, which rotates at 256 KiB and keeps `.1` and `.2`.

## Gaps 1, 2 and 5: liveness, deadlines and quits

**Child side, in `watchdog.rs`.** Each tick, the watchdog writes the beat whenever a supervisor started the app. The beat carries `stuck_ms` from the existing `diagnose`.
- `restart()` writes phase `froze` before it exits.
- A new `watchdog::quitting(restart: bool)` records when the quit started and writes a `quitting` or `restarting` beat right away. It is called just before `QuitLimit::arm` in `aura-desktop/src/lib.rs` `run_on`, and in `aura-cli/src/runner/mod.rs`; the power menu's Restart passes `restart: true`.
- While quitting, the watchdog never does its freeze restart (no exit 75). Once a quit has run for 30 s, it records `quit_overdue` and SIGKILLs its own process, so an app nobody supervises can't hold the database lock forever either.
- `aura-desktop` `run_window` writes a `starting` beat first thing. A Restart that `exec`s in place therefore clears the old `quitting` state at once.

The watchdog's choice becomes a pure function, `decide(stall, supervised, quitting_for)`, so it can be tested directly.

**Supervisor side.** A pure `health(seen, now, limits)` returns one of `Fine`, `Frozen`, `QuitOverdue` or `ExitHung`:
- `starting`, no beat yet, or a beat from another pid is `Fine`. The check arms at the app's first beat.
- `running` is `Frozen` once `stuck_ms` plus the silence since the last `seq` change reaches `FREEZE_LIMIT`.
- `quitting` and `restarting` are overdue past `quit_deadline`.
- `froze` is hung past `froze_grace`.

On any verdict other than `Fine`, the supervisor writes a record (`app_unresponsive`, `app_quit_overdue` or `app_exit_hung`) with the child's `/proc` state and threads, then sends SIGKILL. If the process is still there after `kill_wait`, it writes `app_unkillable` once.

**Classifying how the app ended.** `end_of` now takes an `Ending` struct: code, signal, whether a stop was asked, how long it ran, the last phase, and why the supervisor killed it, if it did. The rules, in order:
1. A stop signal the supervisor passed on, a `quitting` phase, or a `QuitOverdue` kill is a quit. This holds whatever the exit code or signal, so a quit the user asked for is never restarted (gap 5).
2. Exit code 0, SIGTERM, SIGINT or SIGHUP is a quit.
3. A `froze` or `restarting` phase, a `Frozen` or `ExitHung` kill, or exit code 75 is restarted.
4. Otherwise the existing settle and crash rules apply.

`how_it_ended` will say, for example, "froze; ended by its supervisor".

Taken together:
- A hang while shutting down that the user did not ask for (the watchdog's own exit, a Restart, or anything still in `running`) is ended and started again within its limit (gaps 1 and 2).
- A hang during a quit the user asked for is ended within 40 s and not started again (gap 5).
- Either way, the database lock is freed within a bounded time.

## Gap 1, continued: a relaunch never waits without end

A process stuck in uninterruptible kernel sleep cannot be ended from user space. This is the one case outside our control; the doc names it, and the supervisor records it as `app_unkillable`.

Before a new supervisor starts its child, a new Linux-only `supervise/takeover.rs` looks at the other run folders under `AURA_HOME/run/`. A pure `verdict(...)` decides what to do with each predecessor:
- If its app is quitting, restarting or has `froze`, the new launch waits for it to end, bounded by that phase's deadline plus `kill_wait` (about 50 s at most). This replaces failing at once on the lock.
- If the predecessor's supervisor is dead, its app is an orphan. The new launch kills it itself (SIGKILL, pid checked against `start_ticks`) when its deadline passes, or when it is `running` but its `seq` doesn't change within two ticks.
- A healthy app, or one whose supervisor is still alive and running, is left alone. Its own supervisor handles a freeze.
- A run folder whose supervisor and app are both dead is removed.

The new launch records `relaunch_waited` and `app_taken_over`.

## Gap 3: the panel shows the supervisor's real state

`event_loop/programmed/supervisor.rs` gets a `Liveness` with three values, decided by a pure function:
- `Dead` when `getppid()` is no longer the supervisor's pid. An orphaned child is re-parented, so this is certain.
- `Stale` when `supervisor.json` is missing, or its `seq` hasn't changed in 30 s by the app's monotonic clock.
- `Watching` otherwise.

A new task, `programmed::start_supervisor_watch(hub, commands, quit)`, is spawned next to `swarm_log::start` in `event_loop/mod.rs`. Every 10 s it reads the status and Recent off the runtime (`spawn_blocking`) and stores them in the table. When something changed, it sends `SetProgrammedInstances`, and `channels::send_channels` for the MEMBERS row.

`supervisor_instance` maps each value to the existing `InstanceState`, so the UI crates need no change:

| Liveness | State | Title | Error |
|---|---|---|---|
| `Watching` | Running | as today | none |
| `Stale` | Stuck | "Stale: last checked on the app N min ago" | says crashes may not be restarted |
| `Dead` | Stopped | "Dead: the supervisor (pid N) ended; this app is not watched" | "quit and start the app to watch it again" |

## Gap 4: no dependence on the terminal

- The supervisor no longer treats SIGHUP as a stop. It registers SIGHUP and ignores it. SIGTERM and SIGINT are still passed on, so Ctrl+C still quits.
- The child starts in its own process group (`CommandExt::process_group(0)`, safe and stable since Rust 1.64). The terminal's SIGHUP and SIGINT then reach only the supervisor, which decides what to do.
- The child's stdin is `/dev/null`. Its stdout and stderr are pipes the supervisor relays on its own threads (`supervise/unix/relay.rs`).
  - A reader thread pushes into a bounded channel and drops output when the channel is full. A writer thread writes to the supervisor's own output and ignores errors.
  - A closed or stuck terminal therefore never blocks the app, never makes the app's writes fail, and never blocks the supervisor's checks.

## Gap 6: a real crash, tested

The supervisor is refactored so a test can run it in-process: `Supervisor { child: ChildSpec, home, run_dir, limits }`, with `Limits::default()` holding the production values. `supervise.rs` (463 lines) becomes `supervise/` with `mod.rs`, `end.rs`, `crashes.rs`, `health.rs`, `takeover.rs`, `unix/{mod,child,relay}.rs` and test files, keeping every file under 500 lines and every function under 50.

The process tests run real `sh` children, with short limits and a temp `AURA_HOME`. Each test waits for the supervisor's `run()` to return, wrapped in a `tokio::time::timeout` as a safety net only:
- **SIGSEGV.** The child runs `ulimit -c 0; [ -e $M ] && exit 0; : > $M; kill -s SEGV $$`. The test asserts the child ran twice, that there is an `app_restart` record with "crashed (signal 11)", and that it took well under 10 s. The user's app is never touched.
- **Frozen but alive.** The child writes a beat with a huge `stuck_ms` and then runs `exec sleep 600`. It must be ended (`app_unresponsive`) and started again.
- **A quit that hangs.** The child writes a `quitting` beat and then sleeps. It must be ended (`app_quit_overdue`), and there must be no `app_restart`.
- **The watchdog's exit hangs.** The child writes a `froze` beat and then sleeps. It must be ended and started again.
- **Terminal independence.** The spawned child must have its own process group. The relay must let a child that writes 8 MiB exit even when the sink blocks forever or errors.
- **Takeover (Linux only).** An orphaned `sleep` whose `quitting` beat is past its deadline is killed, while a healthy one is left alone.

## Gap 7: Recent reads across log rollovers

`read_recent` becomes `recent_across(paths)`. It reads `supervisor.jsonl`, then `.1`, then `.2` (each at most 256 KiB, so each is read whole) until it has `RECENT` (10) records, newest last. `event_of` also shows the new records: unresponsive, quit overdue, unkillable, taken over, and the supervisor's start and end.

Records from before this change stay in the swarm journal only. The decision is not to backfill them into the new journal.

Tests:
- Records split across `supervisor.jsonl.1` and `supervisor.jsonl` come back in order.
- Writing through the rotating journal with a tiny limit, then reading back, loses nothing.

## Docs, changelog and checks

- **New `docs/app-supervisor.md`.** How it works, the analysis above, the run folder contract, the limits table, panel states, terminal behavior and what remains out of reach (a hang during startup, before the first beat, and uninterruptible kernel sleep). It also records the decisions:
  - Detach by ignoring SIGHUP rather than daemonizing, so Ctrl+C and live stderr keep working.
  - A dedicated supervisor journal.
  - Monotonic `seq`-based ages instead of comparing wall clocks.
  - The in-app watchdog acts 30 s before the supervisor's backstop.
  - A relaunch waits for a predecessor with a bound, and only kills orphans.
- **Updated docs.**
  - `docs/swarm-journal.md`: the new records.
  - `docs/programmed-agents.md`: the supervisor's states.
  - `docs/running.md`: the `AURA_SUPERVISE` row and the terminal note.
- **Doc comments.** The invariants in `supervise/mod.rs`, `watchdog.rs` and `shutdown/mod.rs` are updated.
- **Changelog.** A new fragment in `repos/aura-harness/changelog.d/<branch suffix>.md`.
- **Checks.** No new dependencies are expected; if a rustix feature changes, run `cargo hakari generate && cargo hakari manage-deps`. From `repos/aura-harness`, run:
  - `cargo fmt`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test -p aura-app` and `cargo test -p aura-desktop`
  - `bash scripts/check_file_size.sh`

  Then ship with `git_ship`.

If the takeover grows well past its outline, I'll land everything else and report it as what's left. The deadlines above already bound how long a relaunch is blocked, so it would be a speed-up rather than a missing fix.
