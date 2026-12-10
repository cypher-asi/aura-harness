# The app supervisor

`aura` opening the desktop window runs itself again as a child and stays
behind as its **supervisor**: a small process with no window, runtime or
queue of its own whose only work is to keep the app up. It starts the
app again after a crash or a freeze, ends a quit that hangs, and tells
the app's panel (the `supervisor` programmed agent, `SUP1`,
`docs/programmed-agents.md`) whether it still watches. `AURA_SUPERVISE=0`
runs the app without one; the terminal app never has one.

Code: `crates/surface/aura-desktop/src/supervise/` (the supervisor),
`crates/surface/aura-app/src/app_log/supervision/` (what it shares with
the app), `app_log/watchdog/` (the app's side),
`event_loop/programmed/{supervisor,watch}.rs` (the panel).

## How it works

```mermaid
flowchart LR
    S[supervisor] -- spawns; app takes its own session,<br/>stdin /dev/null, output relayed --> A[app]
    A -- app.json beat<br/>every 5 s and on start/quit/freeze --> R[(run folder)]
    S -- supervisor.json status<br/>every 5 s --> R
    S -- reads beat every 1 s --> R
    A -- reads status every 10 s,<br/>checks getppid --> R
    S -- records --> J[(supervisor.jsonl + swarm.jsonl)]
```

Each supervisor owns a run folder, `AURA_HOME/run/supervisor-<pid>/`,
named to its app in `AURA_SUPERVISOR_RUN_DIR` and `AURA_SUPERVISOR_PID`,
and removed when it ends. It holds two small JSON files, each written
whole (a temp file, then a rename):

| File | Written by | Fields |
|---|---|---|
| `app.json` | the app's watchdog, each 5 s tick, and at once when the app starts, begins to quit or froze | `pid`, `start_ticks` (Linux `/proc/<pid>/stat` field 22, so a pid used again is never taken for the app), `seq` (up by one each write), `stuck_ms` (how long the watchdog sees the app stuck, 0 when it moves), `phase`, `phase_ms` |
| `supervisor.json` | the supervisor, every 5 s | `pid`, `start_ticks`, `started_ms`, `seq`, `child_pid`, `restarts` |

The app's phases: `starting` (first thing in `run_window`, before its
watchdog runs), `running` (its watchdog started), `quitting` (the window
closed: the user quit), `restarting` (the power menu's Restart), `froze`
(the watchdog is ending it for a freeze).

### Limits

| Limit | Value | Who acts | Then |
|---|---|---|---|
| Freeze limit | 5 min stuck, or 5 min without a new beat | supervisor | SIGKILL, `app_unresponsive`, started again |
| In-app freeze restart | 4 min 30 s stuck | app's watchdog | `stall_restart` with a thread dump, exit 75, started again |
| In-app quit overdue | quit going 30 s | app's watchdog | `quit_overdue`, SIGKILL itself (supervised or not) |
| Quit or Restart deadline | 40 s in `quitting`/`restarting`, or 40 s after a stop was passed on | supervisor | SIGKILL, `app_quit_overdue`; a quit stays ended, a Restart is started again |
| Freeze exit grace | 30 s in `froze` | supervisor | SIGKILL, `app_exit_hung`, started again |
| Kill wait | 10 s after a SIGKILL | supervisor | `app_unkillable`, once |
| Settle | ended within 20 s of starting, for no other reason | supervisor | not started again (`app_gave_up`) |
| Crash cap | 5 restarts in 10 min; pause 2 s doubling to 60 s | supervisor | `app_gave_up` |
| Relaunch wait | at most 50 s | a new launch | starts its app anyway |

### How an ending is read

In order (`supervise/end.rs`, `end_of`):

1. A stop the supervisor passed on (Ctrl+C, SIGTERM), a `quitting` beat,
   or a kill for an overdue quit is a **quit**, whatever the exit code or
   signal. A quit the user asked for is never started again.
2. A `froze` or `restarting` beat, a kill for a freeze, a hung freeze
   exit or an overdue Restart, or exit code 75 is **started again**.
3. Exit 0, SIGTERM, SIGINT or SIGHUP is a **quit**.
4. Anything else is a **crash** (started again) if the app ran for 20 s,
   else a **failed start** (not).

## What the audit saw

The supervisor used to wait only for its child to exit; freeze detection
lived entirely in the app, in its watchdog thread, which after 5 minutes
stuck wrote `stall_restart` and exited with 75 (a SIGKILL thread 10 s
later as a backstop).

- **The 301 s restart was that in-app watchdog**: 5 minutes, checked on
  its 5 s tick, gives 300 to 305 s. Freezes of a running app were caught,
  but only from inside the app.
- **The 20-minute shutdown hang** was a case nothing outside the app
  watched. During a quit the app's threads are already going away, and
  three things stop an in-app watchdog from ending the process: Rust's
  `exit` parks any second thread that calls `exit` forever, so the
  watchdog's own exit can't run while the main thread or the quit-limit
  thread is stuck in `exit`; a thread in uninterruptible kernel sleep
  (a GPU driver, a disk) makes the process ignore even SIGKILL until it
  wakes; and once `exit_group` began, the watchdog thread is gone.
- **Relaunches were refused** because the hung process still held the
  data directory's RocksDB lock, so every new app failed at once ("it
  ended as it started").
- **A quit that took 5 minutes could come back**: the watchdog saw the
  quit as a freeze and exited with 75, which the supervisor restarted.

The fix doesn't depend on which of the three it was: the supervisor now
has its own check and its own deadlines, and when it ends an app it
records the process's kernel state and each thread's `wchan`, so the next
occurrence names its cause.

## The terminal

- The supervisor ignores SIGHUP: closing its terminal leaves it running.
  SIGTERM and SIGINT are still passed on, so Ctrl+C still quits both.
- The app takes a session of its own as it starts (`setsid`, in
  `supervise::parent`), so it has no controlling terminal: the terminal's
  SIGHUP and Ctrl+C reach only the supervisor, which decides. The
  supervisor starts it in its own process group for that, since a group
  leader can't take a session.
- Nothing the app runs can have job control stop it. It used to run in a
  background process group on the supervisor's terminal, and the kernel
  stops such a group whole when any process in it reads or sets up that
  terminal: a startup `git fetch` whose ssh asked for a passphrase on
  `/dev/tty` froze the app and every fetch with it (all threads in `T`,
  `do_signal_stop`), until the freeze limit killed it. Without a terminal,
  such a prompt fails, and the fetch with it.
- The app's stdin is `/dev/null`; its stdout and stderr are pipes the
  supervisor relays on threads of its own (`supervise/unix/relay.rs`). The
  reader never waits on the terminal: past 256 queued chunks it drops
  output. A closed or stuck terminal never blocks the app, never fails its
  writes and never blocks the supervisor's checks.

## A launch after a hang

Before a new supervisor starts its app (Linux, `supervise/takeover.rs`),
it looks at the other run folders:

- An app quitting, restarting or exiting after a freeze is waited for, up
  to 50 s in all, instead of starting an app that fails on the lock.
- An app whose supervisor died (an orphan) is killed by the new launch
  once it is past its deadline, frozen, or (running) without a new beat
  for 12 s. The pid and its start time must both match.
- A healthy app, or one whose supervisor still runs, is left alone.
- A run folder with nobody alive in it is removed.

## The panel

The supervisor's instance (`SUP1`) shows its real state, checked every
10 s by the app: `running` while this app's parent is still the
supervisor and its status changed in the last 30 s (by the app's own
clock); `stuck` (Stale) when the status stops changing or is missing;
`stopped` (Dead) when the app's parent is no longer the supervisor.
RECENT lists the last 10 of the supervisor's records from
`logs/supervisor.jsonl`, `.1` and `.2`, newest file first, so a restart
just before a rotation still shows.

## Out of reach

- **A hang during startup**, before the app's watchdog runs: the beat
  says `starting` and the supervisor gives it time. Ctrl+C (passed on,
  then killed past 40 s) or closing it ends it.
- **Uninterruptible kernel sleep** (`D` state): no signal ends such a
  process until the kernel wakes it. The supervisor records
  `app_unkillable` with the threads' `wchan`, and a new launch waits at
  most 50 s for it before starting anyway.

## Decisions

These are the choices made; each can be changed.

- **Detach by ignoring SIGHUP, not by daemonizing.** Ctrl+C keeps working
  and stderr still shows live in the terminal while it is open.
- **One liveness signal, a beat file**, not a pipe or a socket: it
  survives the supervisor or the app restarting, a new launch can read a
  dead launch's, and it needs no thread of the app beyond its watchdog.
- **Ages by `seq` on the reader's monotonic clock**, never by comparing
  wall clocks across processes: a machine waking from sleep is not a
  freeze, and a writer that died shows as a `seq` that stops.
- **The app's watchdog acts 30 s before the supervisor**, so its thread
  dump and clean exit usually come first; the supervisor's SIGKILL is the
  backstop.
- **A quit the user asked for is never a freeze or a crash.** The phase
  is written before the quit's first step; the watchdog stops freeze
  restarts then and kills a quit past 30 s itself.
- **A relaunch waits with a bound and kills only orphans**: an app whose
  own supervisor runs is that supervisor's to end.
- **A journal of its own**, `logs/supervisor.jsonl` (256 KiB, two rotated
  files), besides the swarm journal, so RECENT reads a short history that
  the busy swarm journal can't roll away. Records from before it existed
  are not copied over.
- **Kill the app only, not its process group**: as after a crash, the
  commands the app ran are left to end on their own.
