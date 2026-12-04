---
name: Stop and archive members while they boot
overview: Let a coordinator's manage_members stop/archive, and assign withdraw of a starting member's only work, cancel a cloud member's start wherever it is. Anything the start already made is cleaned up, and a cancelled start can never begin its first turn. Covered by loop-level tests for every startup phase and the boot-finishes-as-cancel-arrives race, plus an engine test showing a dropped provision leaves no machine behind.
created_at: 2026-12-04T06:44:54Z
author: 43e4f78015e63020b6eec3e1bc825ca73c6d36aec52893140541cf9a066ef72a
model: claude/claude-opus-5-5
machine: aura-rus336-43e4
todos:
- id: engine-guard
  content: Add fleet/unkept.rs guard and use it in create_machine; engine test for a dropped create
  status: pending
- id: starts-module
  content: 'Add cloud/cancel_start.rs: Starts, cancel_start, start_under_way, until_cancelled, abandon'
  status: pending
- id: wire-placing
  content: 'Register tokens in place(), honor cancel in place_reported, skip held starts in on_archive, cancel: None in replace.rs'
  status: pending
- id: settle
  content: 'settle_start: cancelled branch drops failure, abandons leftovers, never starts queued first turn'
  status: pending
- id: coordinator-actions
  content: stop/archive cancel starts; CancelStart action; refusal changes; chat lines; recovery start_wait
  status: pending
- id: withdraw
  content: assign withdraw and todo reassignment cancel a starting member's only work via the loop
  status: pending
- id: descriptions
  content: Update manage_members, assign withdraw and coordinator prompt text
  status: pending
- id: tests
  content: Add event_loop/tests/cancelled_starts.rs covering each step, races, held start, withdraw
  status: pending
- id: verify-ship
  content: fmt, clippy, tests, file-size check, changelog entry, git_ship
  status: pending
---

# Stop and archive members while they boot

Let a coordinator's manage_members stop/archive, and assign withdraw of a starting member's only work, cancel a cloud member's start wherever it is. Anything the start already made is cleaned up, and a cancelled start can never begin its first turn. Covered by loop-level tests for every startup phase and the boot-finishes-as-cancel-arrives race, plus an engine test showing a dropped provision leaves no machine behind.

## Todos

- [ ] Add fleet/unkept.rs guard and use it in create_machine; engine test for a dropped create
- [ ] Add cloud/cancel_start.rs: Starts, cancel_start, start_under_way, until_cancelled, abandon
- [ ] Register tokens in place(), honor cancel in place_reported, skip held starts in on_archive, cancel: None in replace.rs
- [ ] settle_start: cancelled branch drops failure, abandons leftovers, never starts queued first turn
- [ ] stop/archive cancel starts; CancelStart action; refusal changes; chat lines; recovery start_wait
- [ ] assign withdraw and todo reassignment cancel a starting member's only work via the loop
- [ ] Update manage_members, assign withdraw and coordinator prompt text
- [ ] Add event_loop/tests/cancelled_starts.rs covering each step, races, held start, withdraw
- [ ] fmt, clippy, tests, file-size check, changelog entry, git_ship

<!-- end of generated header: edit below -->

## What blocks the stop today

A new member of a cloud channel boots in three phases. First it sits in `AgentHub::cloud_starts` after `add_agent_placed`, waiting for its first work. Then `start_in_cloud` (`event_loop/cloud/member_start.rs`) connects and calls `place` (`cloud/placement.rs`), which spawns a task running `CloudHub::place`: plans, repo, snapshot, quota, create, configure, claim, sync files and import record. That is the "Starting 3/9 · Preparing project snapshot" row. While the task runs, a `MoveMark` holds the member as moving, `status.is_starting` is set, and its first assignment waits in `state.queued`. Finally the loop hears `Ended::Move`, `settle_start` runs, and `start_next` starts the first turn.

The coordinator has no way into any of that:

- `stop` in `agents/coordinated.rs` only acts when `hub.is_running` or `cloud.is_running`, so a booting member gets "it isn't working".
- `archive_refusal` refuses whenever `status.is_starting` or `cloud.is_moving` ("it is starting or moving on a cloud machine; wait until it is done"). It also refuses when anything is queued, and a starting member always has its first assignment queued.
- `assign` with `withdraw` (`inbox/assignments.rs::take_back`) only marks the assignment as withdrawn. The machine still boots, and the work is dropped only once the boot ends.
- Nothing can stop the placing task. Dropping `hub.place` partway (which `START_TIMEOUT` already does) can leak a machine: boxd may still be creating it, or it may be waiting in `await_up` before `VmFleet::keep_claiming` tracks it.

Local members have no boot phase. Their worktree is made synchronously in `give_own_folder` before they are registered, so a coordinator can't see a half-made one. Archive already releases worktrees. So this change touches only the cloud start path.

## How cancelling works

A new module, `event_loop/cloud/cancel_start.rs`, owns cancellation. `Shared` gets one field, `starts: Starts`, which holds two things:

- A `CancellationToken` for each member start under way. `place()` registers it, only for `Start::Member`. The loop removes it in `settle_start`.
- A set of members whose cancelled start is still being cleaned up (`abandoning`).

Only the loop settles a start. That one rule covers every race:

```mermaid
flowchart LR
  A[coordinator: stop / archive / withdraw] --> B[loop: cancel_start]
  B --> C[cancel token, drop queue, give up asks, clear starting row]
  C --> D[placing task stops at once, ends console, drops MoveMark]
  D --> E[loop: Ended::Move -> settle_start]
  E -->|token was cancelled| F[abandon: recall if placed, else destroy leftover machine]
  F --> G[start_next: only work sent after the cancel, as a fresh start]
```

`cancel_start(state, agent, why) -> bool` runs on the loop and does six things:

- It removes the member from `cloud_starts`.
- It cancels the start's token, if there is one, and leaves the token in the map so the settle can see the cancel.
- It releases a `Hold::Start` or `Hold::CloudBinary` (a failed start waiting for a retry), unparks the inbox and clears the row's failure note.
- It calls `status.set_starting(agent, false)`, which also clears the start steps.
- It drops the member's queue with `queued.drop_all`, then calls `hud::send_queued`.
- It calls `inbox::give_up_all(why)`, so other senders hear it stopped. Work the coordinator took back is dropped silently, as today. Then it sends the agent list.

It returns whether any start was under way. `start_under_way(state, agent)` uses the same tests without changing anything, so the refusals can call it.

The placing task wraps its start in `until_cancelled(token, work)`, a biased `select!` that prefers a finished place. When the token fires, the task drops `hub.place` wherever it is and returns "Start cancelled before its first turn." It writes nothing to `failed_starts` and sends no `SetSandboxRemote`. It does the same if the place finished but the token was cancelled meanwhile. The console then ends and the mark drops as usual.

`settle_start` gets a branch at the top: if `starts.settle(agent)` says the start was cancelled, it removes any `failed_starts` entry, so a cancelled start is never failed, held or reported. It then calls `abandon` and returns `false`. Returning `false` lets `start_next` run, but it finds nothing, because the queue was emptied at the cancel. Work sent after the cancel waits while the cleanup holds the member as moving, then starts a fresh boot.

`abandon` takes a new `MoveMark`, adds the member to `abandoning`, and spawns `abandon_machine(hub, agent)`:

- If the hub places the member (place finished just as the cancel came), it tries `hub.recall(agent, "start cancelled", ..)`, then falls back to `hub.recall_anyway`. The member never ran a turn, so nothing is lost. On success it marks the member's local session stale, drops its plans and sends `SetSandboxRoot(project folder)`, as `placement::recall` does.
- Otherwise it runs `hub.fleet().destroy(&hex, "start cancelled")`, which covers a machine the fleet tracks (configure, claim and sync stages). It does not touch a machine `place` refused as `AlreadyHasMachine`.
- It says one line in the member's chat only if a machine was destroyed or could not be. It logs with `tracing` either way.

`on_archive` skips members in `starts`, so archive and the cleanup never recall the same machine twice.

## No machine leaks when a provision is dropped (engine)

There is a new file, `aura-engine-cloud/src/fleet/unkept.rs`, with a guard called `Unkept`. `create_machine` in `fleet/provision.rs` changes as follows:

- It spawns `provider.create` on its own task, using clones of `Arc<dyn VmProvider>`, `NewMachine` and `MachineOrigin`. A dropped waiter then never cuts off a create that boxd is already doing. The guard holds the `JoinHandle`, and holds the machine's name once the create answers.
- If the guard is dropped while still armed, it spawns a destroy of that machine, waiting for the create to answer first if it is still pending, and logs a `warn!`. This happens when the provision is dropped by a cancel or by `START_TIMEOUT`, between boxd making the machine and `keep_claiming`.
- The guard is disarmed on every error return, which keeps today's error behaviour, and right after `keep_claiming` in `provision_reported`. There is no await between those two points.
- If there is no runtime (shutdown), it only logs. The orphan sweep at the next hub start still covers archived agents.

## What the coordinator can call

`agents/coordinated.rs` changes three things:

- **stop**: if the member isn't running but `start_under_way` holds, it calls `inbox::take_back`, then `cancel_start` with a "start cancelled" note. It answers "stopped before its first turn: its start was cancelled and anything it made is let go; your work for it was taken back: assign again to start it afresh."
- **archive**: `archive_refusal` refuses moving only when the member is moving and its start is not under way ("it is moving between machines; wait until the move ends"). It refuses on queued work only when its start is not under way. In the archive loop, each subtree id gets `cancel_start(state, id, inbox::ARCHIVED)` before the existing `give_up_all`. Members that are working are still refused with "stop it first". A first turn that has begun on its new machine is a turn, so `stop` already works on it.
- **MemberAction::CancelStart**: a new internal variant in `coordinator_view/members/desk.rs`, marked `#[serde(skip_deserializing)]` so `manage_members` can't name it; `NAMES` is unchanged. The loop runs it only when the member owes nothing that wasn't withdrawn, and when every queued item is withdrawn work. Otherwise it answers "it has other work waiting, so its start goes on". `chat_line` gets a line for it, and Stop's line becomes "stopped this member".

`inbox/withdraw.rs` gets three helpers: `owes_live(hub, member)`, `is_withdrawn_work(hub, member, text)` (a peek, unlike `take_withdrawn`), and `async cancel_start_if_idle(hub, coordinator, member) -> Option<String>`. The last one only acts when the member shows as starting or is held for a start. It then posts a `CancelStart` `MemberAsk` and waits for the answer, with the same timeout as `ask_loop`. `assignments.rs::take_back` becomes async and appends the outcome, for example "It hadn't started, so its start was cancelled." Members a todo was taken from by reassigning it go through the same helper.

## Tool descriptions

- The `manage_members` definition becomes: "`stop` a turn, or a member still starting at any step (its start is cancelled and its machine let go; your work for it is taken back), `archive` finished members or ones still starting".
- The `withdraw` description in `subagents/task_tool.rs` adds: "A member still starting whose only work this was stops starting."
- The coordinator prompt line in `channels/prompt.rs` becomes: "`manage_members` stops (a turn, or a start at any step), retries or archives members; …".

## Tests

There is a new module, `event_loop/tests/cancelled_starts.rs`, with a `mod` line in `tests/mod.rs`. It uses the fixture, `channel_with_member`, `assign_footer` and `handle_member_ask`. A `#[cfg(test)]` helper, `CloudState::begin_test_start(agent) -> CancellationToken`, registers a token, marks the member moving and calls `begin_start`.

- **Every step, table-driven**: plans, repo, snapshot, quota, create, configure, claim, sync_files and import_record, each reached via `status.start_stage`. Stop gives Ok, cancels the token, and leaves the row neither starting nor holding a step, with an empty queue and nothing owed. Then `handle_ended(Ended::Move)` runs no turn and shows no failure.
- **Waiting for its first work** (in `cloud_starts`): stop and archive both work, and the assignment delivered later is dropped, not booted.
- **Archive mid-start**: the member is archived, its token is cancelled, and the settle starts nothing.
- **Race, start succeeded**: Ended::Move is still pending when the stop is handled. Settling afterwards runs no turn.
- **Race, start failed**: same, with `fail_test_start`. The member is not failed, not held, and the coordinator gets no report.
- **Race, placed**: uses `CloudState::with_hub` with a FakeProvider hub and `hooks::insert_placement`, after adding the machine to the fake. The settle starts the cleanup, the member stays moving with no turn, and when the cleanup's `Ended::Move` is received from `take_ended()` and handled, the hub no longer places it and the fake has no machine.
- **Held start**: `recover::hold_start`, then stop, releases the hold, and `recover::tick_at` well past the due time starts nothing.
- **Cleanup under way**: archive is allowed while abandoning.
- **assign withdraw** of a starting member's only work cancels its start and says so. With a user message also queued, the start goes on.
- **until_cancelled** (unit tests in `cancel_start.rs`): cancelled while pending gives `None` and drops the work (checked with a drop flag). Done and cancelled together gives `Some`. With no token it runs to the end.
- **Engine** (`fleet/tests/cancelled_create.rs`): a provision dropped during the create stage (`FakeProvider::boot_slowly`, with paused time if needed) leaves no machine in `fake.machine_names()` once the guard's task has run (wait with a bounded `yield_now` loop, not sleeps). A provision that errors keeps today's calls.
- **Existing test**: `managed_members.rs` still sees "it isn't working" for an idle, not-starting member.

## Decisions

- Archiving a member whose first turn already runs is still refused with "stop it first". Once the turn has begun it is a turn, and `stop` ends it. Cancelling covers everything up to that point, and a cancelled start can never begin it.
- The project snapshot build is shared by the project's starts, so a cancel only stops waiting for it. The build goes on for the others, and its builders delete themselves.
- The connect step runs on the loop, so a cancel that comes during it is handled right after it.
- A start that fails by timing out (`START_TIMEOUT`) gets the engine guard but not the new fleet cleanup. A machine already claimed by then is left as today. This will be raised in the report as a follow-up, not changed here.

## Shipping

Work on this task's branch, `aura/stop-and-archive-members-while-they-boot-rus336`. Write `repos/aura-harness/changelog.d/stop-and-archive-members-while-they-boot-rus336.md`. From `repos/aura-harness`, run `cargo fmt --all`, `cargo clippy -p aura-app -p aura-engine-cloud --all-targets -- -D warnings`, `cargo test -p aura-engine-cloud fleet::`, `cargo test -p aura-app event_loop::` and `bash scripts/check_file_size.sh`. `cloud/mod.rs` sits at 492 lines, so add only the mod line, the field and the re-exports there. Then `git_ship`. The report should cover what blocked the stop and what looked odd in the merge queue: q952, q951, q894 and q889 each landed as two or three merge commits seconds apart.
