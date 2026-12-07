---
name: Archive finished task sub-agents
overview: Archive `task` sub-agent instances once their final report reached their parent, locally on that event and on cloud only on an explicit "done" signal from the node, through the existing finished-member checks; new work for the sub-agent cancels the pending archive.
created_at: 2026-12-07T18:41:35Z
author: b980564a20ad93c80f26163ccd8cb5c0b3210d31cbbeb4e0bddb11455323c53f
model: claude/claude-opus-5-5
machine: aura-rus662-b980
todos:
- id: flows
  content: Flows::report_delivered / work_came, and loop wiring (spawn.rs, run.rs, delivery, start_work, archive message)
  status: pending
- id: engine
  content: 'aura-engine host: reported flag, answered list, AgentHost::answered + tests'
  status: pending
- id: protocol
  content: MeshFrame::SpawnsDone + MeshSpawnDone, protocol 3, round trip test
  status: pending
- id: node
  content: aura-node watch sends SpawnsDone
  status: pending
- id: cloudhub
  content: aura-engine-cloud CloudHub note/take done spawns + tests
  status: pending
- id: app-cloud
  content: app publisher marks done spawns; app tests local, cancel, cloud
  status: pending
- id: checks
  content: fmt, clippy, tests, file size, changelog, ship
  status: pending
---

# Archive finished task sub-agents

Archive `task` sub-agent instances once their final report reached their parent, locally on that event and on cloud only on an explicit "done" signal from the node, through the existing finished-member checks; new work for the sub-agent cancels the pending archive.

## Todos

- [ ] Flows::report_delivered / work_came, and loop wiring (spawn.rs, run.rs, delivery, start_work, archive message)
- [ ] aura-engine host: reported flag, answered list, AgentHost::answered + tests
- [ ] MeshFrame::SpawnsDone + MeshSpawnDone, protocol 3, round trip test
- [ ] aura-node watch sends SpawnsDone
- [ ] aura-engine-cloud CloudHub note/take done spawns + tests
- [ ] app publisher marks done spawns; app tests local, cancel, cloud
- [ ] fmt, clippy, tests, file size, changelog, ship

<!-- end of generated header: edit below -->

## Approach

Take RUS655's plan. A sub-agent's report reaching its parent becomes a finished completion in `factory::Flows` (the same `Completion` map #844 keeps), marked as already observed (`Deferred`) because the sub-agent's work has settled by then. `agents::archive_finished` / `retry_finished` then archive it through the existing `eligible` checks (nothing running, queued or owed, no recovery hold, no task-board entry, no factory stage, not a coordinator or lead) and `verify_finished` (no unsaved checkpointed work). Only the sub-agent's own subtree is archived, so its parent and its permanent agent (a definition, not a registry row) stay.

## Local

- `Flows::report_delivered(agent)` inserts a `Deferred` completion and remembers it was a sub-agent's report. `Flows::work_came(agent)` drops that completion (only for reported sub-agents; members keep #844's semantics).
- `subagents/spawn.rs`: once `run_waited` hands the result back, or `run_detached` sent its notice, every attempt's instance (first and the Gate retry) is marked, unless it is already running again; the hub wakes the loop through `spawn_finished`.
- `run.rs`: the `SpawnFinished` arm runs `agents::retry_finished` after parking, so the archive happens promptly; the sweep retries it otherwise.
- New work cancels: `delivery::submit` and `start_work` call `work_came`.
- `archive_done` tells a non-member sub-agent's chat it was archived after its report, rather than the member text.

## Cloud

- Protocol: new `MeshFrame::SpawnsDone { agents: Vec<MeshSpawnDone> }` (agent, parent, answered_ms), the whole set the node remembers, sent on connect and on change. `MESH_PROTOCOL` goes to 3; older hubs skip the unknown frame.
- `aura-engine` host: an entry is `reported` when its answer reached its parent (the waiter, or a reply routed to the parent) and new work enqueued for it clears that. When a one-shot `task` child retires while `reported`, it goes into a bounded list of answered children (`AgentHost::answered(root)`).
- `aura-node` watch: sends `SpawnsDone` for the hosted roots whenever the set changes.
- `aura-engine-cloud`: `CloudHub` keeps the latest set per node, and `take_done_spawns(ready)` hands each signal out once, only for agents copied as spawned by that node, and only once the app says the agent is ready (registered).
- `aura-app` publisher: marks taken agents `report_delivered` and wakes the loop. Leaving `machine_working` never counts as done.

## Tests

- App, local: a waited `task` sub-agent is archived after its report; the parent and the definition stay.
- App, cancel: work submitted for the sub-agent before the archive keeps it listed after the work ends.
- App, cloud: a machine spawn that stops working stays; after the done signal it is archived.
- Engine-cloud: signals filtered by children, gated by readiness, handed out once. Engine host: waited and nested children land in `answered` once retired. Protocol round trip.

## Decisions

- A failed or cancelled attempt whose result still reached the parent is archived too: it delivered its final report, and the Archive keeps it readable.
- Completions are in memory, as #844's: a sub-agent finished just before an app restart stays listed.
- Cloud signals are handed out once per hub run; a node restart re-sends only what it still remembers (bounded at 256).
