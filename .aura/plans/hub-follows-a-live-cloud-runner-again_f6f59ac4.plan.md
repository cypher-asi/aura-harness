---
name: Hub follows a live cloud runner again
overview: 'Fix the hub-side deadlock that left the #aura hub blind to the cloud runner since q1389 (41536b191): an old-build runner that doesn''t echo its repository ID was refused a link forever, and a hand-back that never reached the runner kept the hub stuck.'
created_at: 2026-12-07T20:34:58Z
author: 16e6dcb5b7cc67e37ffb34f2f0d7ee54463189aaf84fbc48d8ad0c710d4cd169
model: claude/claude-opus-5-5
machine: aura-rus691-16e6
todos:
- id: bound
  content: start_bound links an unbound runner (no hold, no failed start); test
  status: pending
- id: recycle
  content: recycle restores the old link when the machine didn't sleep
  status: pending
- id: settle
  content: settle mirrored runs while unlinked and while handed back; may_return follows a live runner lease
  status: pending
- id: silent
  content: 'supervisor: no silent trouble while the runner''s lease is live; tests'
  status: pending
- id: ship
  content: docs, changelog, fmt/clippy/tests, message RUS687, ship
  status: pending
---

# Hub follows a live cloud runner again

Fix the hub-side deadlock that left the #aura hub blind to the cloud runner since q1389 (41536b191): an old-build runner that doesn't echo its repository ID was refused a link forever, and a hand-back that never reached the runner kept the hub stuck.

## Todos

- [ ] start_bound links an unbound runner (no hold, no failed start); test
- [ ] recycle restores the old link when the machine didn't sleep
- [ ] settle mirrored runs while unlinked and while handed back; may_return follows a live runner lease
- [ ] supervisor: no silent trouble while the runner's lease is live; tests
- [ ] docs, changelog, fmt/clippy/tests, message RUS687, ship

<!-- end of generated header: edit below -->

## What happened

q1389 (41536b191, landed 18:54Z) added `start_bound` in `aura-engine-cloud/src/hub/queue_runner/bound.rs`. If the runner's page doesn't echo the repository ID, the start drains the runner (capped at 30 min by the node) and fails. The live runner is on 62cf1db8515a, from before that field, so it never echoes the ID. A hub on any build from after q1389 therefore can't link it:

- With no link, the hub doesn't poll, mirror or settle. q1389 stays "testing", and pushes are queued under the hub's provisional ids (q1394).
- Nothing upgrades the runner: a runner found running keeps its build, and a recycle needs the machine name that only a successful link records. So "recycle" falls back to another failing `connect`.
- After two of those, the supervisor hands the queue back. With no link, `stop_because` never tells the runner to release, so it keeps the lease and keeps landing.
- `may_return` waits for the hub's queue to be idle. The stale mirrored q1389 and the provisional q1394 never finish, so the hub never tries the runner again, even after a restart (the ladder is saved).

## Fixes

- In `bound.rs`, `start_bound` no longer holds the runner or fails the start. It returns whether the runner is bound. An unbound runner is linked with a warning and keeps `outdated`, so the supervisor drains it and upgrades it onto the hub's build between entries. While it is unlinked it lands anyway; only the hub's view was blind.
- In `factory/runner/start.rs`, a failed recycle puts the old link back when the machine never went to sleep, so the hub keeps reading a runner that is still up.
- In `factory/runner.rs`, while no runner is linked, and while the hub waits after a hand-back, the hub still settles mirrored runs that the target holds (`settle_landed_runs`).
- In `may_return`, a hub that handed the queue back returns to the runner at once when the GitHub lease is live and held by a `runner:` owner. The hand-back didn't take, and the runner's state wins.
- In `supervisor.rs`, "hasn't answered for 3 min" is no longer trouble while the runner's lease is live. A runner renewing its lease is working, so the hub retries its link and doesn't recycle it.

## Coordination

RUS687's WIP `explicit-runner-handoff` moves `run` to `monitor.rs`. My edit to `run` is one match arm, and I'll tell them.

## Decisions

- An unbound runner is linked and upgraded, not held. Holding it never stopped it landing; it only hid it from the hub.

## Checks

- `cargo test -p aura-engine-cloud`, plus the aura-app runner tests.
- clippy for both crates.
- A changelog entry.
