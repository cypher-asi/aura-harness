---
name: Why the Aura app restarted at 18:09 UTC
overview: Investigation only, with no code change and no ship. The app's freeze watchdog restarted it at 18:09 UTC because the tokio runtime froze. A blocking OS-keyring read stalled after gnome-keyring-daemon crashed. The q1155 landing had nothing to do with it.
created_at: 2026-12-05T19:58:44Z
author: 00552539097359e59d272d95cfec07d0efe5af458bc75eb0549b1599d23952ba
machine: local
todos:
- id: report
  content: 'Send COO2 the report: the cause, the evidence, the verdict and the recommended fix'
  status: completed
- id: followup
  content: Propose the keyring off-runtime fix as a separate task
  status: completed
---

# Why the Aura app restarted at 18:09 UTC

Investigation only, with no code change and no ship. The app's freeze watchdog restarted it at 18:09 UTC because the tokio runtime froze. A blocking OS-keyring read stalled after gnome-keyring-daemon crashed. The q1155 landing had nothing to do with it.

## Todos

- [x] Send COO2 the report: the cause, the evidence, the verdict and the recommended fix
- [x] Propose the keyring off-runtime fix as a separate task

<!-- end of generated header: edit below -->

## What happened

The user's desktop app runs under its own supervisor: `cargo run` started pid 2798157 at 15:21:57 UTC, and that process supervises child pid 3051302. The only restart after the q1155 fast-forward (16:29:12 UTC, per the checkout's reflog) happened at **18:09:10 UTC**, 1h40m later. The cause was the app's freeze watchdog. Neither the merge nor any rebuild played a part.

- `~/.aura/logs/swarm.jsonl` shows a `stall` with `what=runtime` at 18:05:40 (stuck 62s). It is followed by `stall_restart` with exit 75 at 18:09:10 (stuck 272s), then `app_restart how=froze` and `app_start pid 3051302` at 18:09:12. `~/.aura/logs/supervisor.jsonl` has the same `app_restart` record.
- `aura.log` goes silent after 18:04:05 and resumes with "aura desktop app started" at 18:09:12. All 23 agents were idle.
- The stall started at about 18:04:38. That is the same second `gnome-keyring-daemon` (pid 2764837) aborted with SIGABRT: `plain_negotiate: assertion 'session' failed`, then a coredump, then "restart counter is at 7".
- The watchdog's thread list shows 8 `aura-agent` threads in `futex_do_wait` and one in `poll_schedule_timeout`. That one thread is a libdbus call looping on `connection.process(1s)`.

## The same freeze has happened before

There are 4 earlier runtime-stall restarts in the journals. Three of them start within a second of a gnome-keyring crash (coredumpctl):

| Stall began (UTC) | Keyring crash (UTC) | Restart |
|---|---|---|
| 2026-12-04 23:07:54 | 2026-12-04 23:07:54 | 23:12:55 |
| 2026-12-05 14:29:30 | 2026-12-05 14:29:30 | 14:34:02 |
| 2026-12-05 18:04:38 | 2026-12-05 18:04:38 | 18:09:10 |

gnome-keyring-daemon has crashed about 20 times since Nov 29.

## What the evidence rules out

- **q1155 or the fast-forward.** No `app_start` appears near 16:29. `target/debug/aura` was last built at 15:23:03 UTC, so the restarted app is still the build from before q1155. It does not include the switcher change.
- **A crash, panic or OOM kill.** There is no OOM or kernel event. The only coredumps are gnome-keyring's.
- **A file watcher, self-update or systemd restart.** The only restart-on-new-build at 16:25 was the cloud merge-queue runner VM ("upgrading it"), not the local app.

## The code path

1. The app reads the OS keyring synchronously, with no timeout, on tokio worker threads. Examples are `Vault::zos_session`, which re-reads every 30s (`ZOS_SESSION_TTL`), and `read_tokens`. Both live in `crates/auth/aura-auth/src/vault/mod.rs` and go through `SecretSlot::read` in `vault/slot/mod.rs`, which also retries 3 times with `std::thread::sleep`.
2. keyring 3.6.3 with `sync-secret-service` uses `dbus-secret-service`. `get_password` unlocks the item first. After gnome-keyring is restarted, the login keyring is locked, so the unlock raises a Secret Service prompt. `execute_prompt` then waits for up to one year (`ONE_YEAR_SECONDS`) in `connection.process(1s)`.
3. One worker blocked in that loop leaves tokio's time and IO driver with nobody driving it; the other workers sit parked on futexes. The heartbeat task never runs, the watchdog (`aura-app/src/app_log/watchdog/mod.rs`) exits with code 75 at `RESTART_AFTER`, and the supervisor starts the app again after 2s.
4. The workspace's keyring has no crypto feature, so aura opens **plain** Secret Service sessions. That is the `plain_negotiate` path in which gnome-keyring asserts and aborts. Aura's own keyring traffic may be what crashes the daemon. This is likely but not proven.

## Verdict

The restart itself is expected behaviour: the supervisor recovered a frozen app as designed. The freeze is a bug in aura: an unbounded, possibly prompting, blocking keyring call on an async worker. A crash of the system's gnome-keyring-daemon sets it off.

## Recommended fix (for a follow-up task)

- Move every `SecretSlot` keyring operation off the tokio workers: use `spawn_blocking` or a dedicated keyring thread, with a bounded wait of about 5s. A timeout counts as `Read::Unanswered`, which keeps the cached session.
- Never let a read open an unlock prompt. One option is a prompt timeout of 0 through `dbus-secret-service`'s `connect_with_max_prompt_timeout`. Another is to detect a locked collection and fall back.
- Read through a single flight, so callers whose cache expired don't pile onto the keyring at the same time.
- Enable keyring's `crypto-rust` feature so sessions use DH rather than plain. This is cheap and may stop the daemon aborts.
- Add a test with a slow or hanging keyring backend, showing the runtime heartbeat keeps running.

## Decisions

- This task delivers only the report. It changes no code, does not touch the user's app or checkout, and does not ship. The fix above is proposed as a separate task.
