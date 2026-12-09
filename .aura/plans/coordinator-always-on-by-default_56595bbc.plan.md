---
name: Coordinator always on by default
overview: 'Find what stops a channel''s coordinator without the user asking, and make coordinators stay on by default: a Stop ends the coordinator''s turn but never leaves it deaf to its members, behind a setting that defaults to on.'
created_at: 2026-12-09T21:46:20Z
author: 7a5b4de4516f5fe37f09584e91fbc3414d6e2f2bd5dd897c3fd618d3e76ce8af
model: claude/claude-opus-5-5
machine: aura-rus800-7a5b
todos:
- id: setting
  content: Add the AlwaysOn setting (AURA_COORDINATOR_ALWAYS_ON, default on) on Inbox and an event_loop::always_on module with stays_on / release helpers
  status: pending
- id: stop
  content: Lift the coordinator's stop barrier when nothing runs (cancel) and at turn end (local and cloud); queue mail during the wind-down instead of dropping it
  status: pending
- id: restart
  content: Don't restore an always-on coordinator as stopped from the saved inbox
  status: pending
- id: tests
  content: 'Tests: stopped coordinator still takes reports, wind-down queueing (local, cloud), restart, setting off, member stop durable, archive paths'
  status: pending
- id: docs
  content: Document mechanisms and the decision in docs/agents.md, the setting in docs/configuration.md, changelog entry
  status: pending
- id: ship
  content: fmt, clippy -D warnings, aura-app tests, file-size check, git_ship
  status: pending
---

# Coordinator always on by default

Find what stops a channel's coordinator without the user asking, and make coordinators stay on by default: a Stop ends the coordinator's turn but never leaves it deaf to its members, behind a setting that defaults to on.

## Todos

- [ ] Add the AlwaysOn setting (AURA_COORDINATOR_ALWAYS_ON, default on) on Inbox and an event_loop::always_on module with stays_on / release helpers
- [ ] Lift the coordinator's stop barrier when nothing runs (cancel) and at turn end (local and cloud); queue mail during the wind-down instead of dropping it
- [ ] Don't restore an always-on coordinator as stopped from the saved inbox
- [ ] Tests: stopped coordinator still takes reports, wind-down queueing (local, cloud), restart, setting off, member stop durable, archive paths
- [ ] Document mechanisms and the decision in docs/agents.md, the setting in docs/configuration.md, changelog entry
- [ ] fmt, clippy -D warnings, aura-app tests, file-size check, git_ship

<!-- end of generated header: edit below -->

## What stops a coordinator today

I went through every path that can stop, suspend, archive or reap a coordinator:

| Mechanism | Where | Default | Hits coordinators? |
|---|---|---|---|
| Durable Stop: one Esc / Stop sets `Inbox::stopped`; from then on every inbox message (member reports, harness and merge-queue notices) is dropped, `submit`/`start_work`/`steer` refuse work, a restart doesn't resume it, and the flag is saved in the inbox file so it outlives restarts. Only the user typing to it, or a new assignment (coordinators get none), lifts it. | `ui_events/chat.rs::cancel`, `inbox/messages.rs::deliver`, `delivery.rs`, `start_work.rs`, `inbox/saved/snapshot.rs` | always, every agent, since a7f7711 (2026-12-07) | **Yes: this is what makes a coordinator look shut down.** |
| Archive when done | `agents/finished.rs::eligible` | on | No: agents that run members are excluded. |
| Idle session cap | `idle_sessions.rs`, `IDLE_SESSIONS_KEPT` = 16 | on | Memory only: a released session reopens from its checkpoint on the next message. |
| Keep-going sweep | `keep_going`, `STALE` 24 h, `AURA_KEEP_GOING` | on | Only stops nudging; never stops the coordinator. |
| Stall sweep, recovery holds | `stalls.rs`, `recover` | on | Hold or fail a turn; the next message still starts one. |
| Cloud machine sleep (a coordinator moved with `/cloud`) | `AURA_CLOUD_IDLE_HIBERNATE_SECS` = 300, `AURA_CLOUD_IDLE_STANDBY_SECS` = 0, boxd backstop 30 min | on | The machine hibernates (disk-only billing) and wakes for the next message. |
| Node chat-run reaping | `aura-node` `CHAT_RUN_IDLE_RETENTION` = 300 s | on | Only frees a run with no client; the next turn opens a new one. |
| App quit / restart | `inbox/saved/resume.rs` | on | Local coordinators live in the app; a turn the quit cut short resumes, saved queues restart, cloud mail is sent again. A Stopped one stays stopped. |
| User actions | `/archive`, Stop, Processes kill | | Explicit; must keep working. |

## What changes

- A new setting, `AURA_COORDINATOR_ALWAYS_ON` (on by default; `0`, `off`, `false`, `no` turn it off), read once into the hub's `Inbox` so tests set it without touching the environment.
- With it on, a Stop on a coordinator stops its running turn, its commands and its queue exactly as today, but it is a stop of that turn: the barrier is lifted as soon as nothing of the coordinator runs (at once when it was idle, else when the stopped turn ends, here or on its machine). Mail that arrives while the stopped turn winds down is queued instead of dropped, and runs once it ended.
- A coordinator saved as stopped by an earlier build is not restored as stopped, so a deaf coordinator comes back after the update.
- Members keep the durable Stop untouched. Archive (`/archive`, archiving the channel) remains the way to put a coordinator away for good. With the setting off, coordinators behave as before.
- Cloud hibernation stays as is: waking on the next message is the cheapest way to get the same behaviour; keeping a machine awake would bill compute while idle. Recorded in `docs/agents.md`, with the setting in `docs/configuration.md`.

## Tests

In `aura-app` event-loop tests: a stopped idle coordinator still takes a member's report; a coordinator stopped mid-turn queues mail during the wind-down and runs it after (local and cloud); a coordinator saved as stopped comes back after a restart; with the setting off the old durable Stop holds; a member's Stop stays durable; archive-when-done leaves a coordinator alone; an explicit `/archive` of a coordinator still archives it.
