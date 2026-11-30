---
name: Coordinator replaces a stuck member's cloud machine
overview: Give channel coordinators `cloud_replace` and `cloud_status` tools. A replace destroys a member's cloud machine and places the member on a fresh one in one step, reusing the code paths `/cloud destroy` and `/cloud` already use, with checks for scope, a busy member, unsaved work and a rate limit.
created_at: 2026-11-30T01:26:13Z
author: e5d40dfeea33e3aa5a8726926baa3517f464426665244253cdcc37d0499cb385
model: claude/claude-opus-5-5
machine: aura-rus207-e5d4
todos:
- id: branch
  content: Confirm branch aura/coordinator-can-replace-stuck-cloud-mach-rus207 is on latest main (else git_start_task)
  status: pending
- id: engine-unsaved
  content: 'Engine: CloudHub::unsaved_work + UnsavedWork in hub/unsaved.rs, with tests'
  status: pending
- id: extract
  content: Extract place_reported (placement.rs) and destroy_reported (move_anyway.rs); move plan_of_model to submit.rs
  status: pending
- id: desk
  content: MachineDesk, MachineAsk, rate limit and pure checks in coordinator_view/machines/desk.rs
  status: pending
- id: loop-wire
  content: AgentHub.machines field; run.rs Arrived::Machine wiring
  status: pending
- id: replace
  content: 'cloud/replace.rs: handle_machine_ask, ReplaceJob, status task; chat/row/channel notes'
  status: pending
- id: tools
  content: cloud_replace and cloud_status tools, inbox::channel_member scope, registration, COORDINATOR_TOOLS, mode gate, prompt rule
  status: pending
- id: tests
  content: 'Tests: pure checks, tool scope, fake-provider replace end to end, offered tool lists'
  status: pending
- id: ship
  content: Docs section 14, changelog fragment, fmt, clippy, tests, file sizes, git_ship
  status: pending
---

# Coordinator replaces a stuck member's cloud machine

Give channel coordinators `cloud_replace` and `cloud_status` tools. A replace destroys a member's cloud machine and places the member on a fresh one in one step, reusing the code paths `/cloud destroy` and `/cloud` already use, with checks for scope, a busy member, unsaved work and a rate limit.

## Todos

- [ ] Confirm branch aura/coordinator-can-replace-stuck-cloud-mach-rus207 is on latest main (else git_start_task)
- [ ] Engine: CloudHub::unsaved_work + UnsavedWork in hub/unsaved.rs, with tests
- [ ] Extract place_reported (placement.rs) and destroy_reported (move_anyway.rs); move plan_of_model to submit.rs
- [ ] MachineDesk, MachineAsk, rate limit and pure checks in coordinator_view/machines/desk.rs
- [ ] AgentHub.machines field; run.rs Arrived::Machine wiring
- [ ] cloud/replace.rs: handle_machine_ask, ReplaceJob, status task; chat/row/channel notes
- [ ] cloud_replace and cloud_status tools, inbox::channel_member scope, registration, COORDINATOR_TOOLS, mode gate, prompt rule
- [ ] Tests: pure checks, tool scope, fake-provider replace end to end, offered tool lists
- [ ] Docs section 14, changelog fragment, fmt, clippy, tests, file sizes, git_ship

<!-- end of generated header: edit below -->

## How it works today

Only the user can replace a member's machine today. They type `/cloud destroy` twice and then `/cloud` in the member's chat. In `repos/aura-harness/crates/surface/aura-app/src/event_loop/cloud/move_anyway.rs`, the first `/cloud destroy` shows `CloudHub::loss_without_copy`. That is a fixed description of what would be lost: it does not look at the machine. The second calls `CloudHub::recall_anyway`, which keeps the records and the changes saved at the last sleep, fetches the commits it still can, destroys the machine and makes the agent local. `/cloud` then runs `placement::place` with `place_request`. Both run on the event loop, which owns `CloudState` and the `CloudHub`.

The coordinator's queue tools (#236) are `Tool`s registered in `harness/kernel.rs`. They hold a `HubLink`, find the caller's channel with `coordinated_channel`, and are offered only to coordinators: they are listed in `COORDINATOR_TOOLS` (`aura-engine-registry/src/definitions.rs`) and added in `subagents/setup.rs`. A tool runs off the loop, so it can't touch `CloudState` directly.

RUS200 and RUS202 fail every claim with "Connection refused". A claim is the exec'd `CLAIM_COMMAND` calling the node over loopback, so the machine's shell answers but its node doesn't. `CloudHub::exec` wakes and claims first and would fail the same way, so the new check calls the provider's `exec` directly.

## The design

The tools stay thin. They read the arguments, check scope, and send an ask to the event loop over a new channel, then wait for the answer. The loop does the checks that need `CloudState`, on the loop without waiting on the network. It then starts a task that runs the unsaved-work check and the replace. The answer comes back as soon as the replace has started or been refused; the tool does not wait the many minutes a placement takes.

```mermaid
flowchart LR
  T[cloud_replace tool] -->|scope: member of my channel| D[MachineDesk ask]
  D --> L[event loop: placed? owner? busy? rate limit? place_request]
  L -->|MoveMark taken| J[task: unsaved_work probe]
  J -->|work found or unreadable, no accept_loss| R[refused + list]
  J -->|ok| X[recall_anyway, then place_reported]
  X --> N[chat, row, channel post]
```

### Engine: reading what would be lost

New file `aura-engine-cloud/src/hub/unsaved.rs` adds `CloudHub::unsaved_work(agent, timeout) -> Option<UnsavedWork>`, which returns `None` for an agent that isn't placed. It returns:

- the machine's name;
- whether the workspace could be read (`checked`), and why not when it couldn't;
- the uncommitted files (`git status --porcelain`);
- the commits on no remote (`git log --oneline --branches --not --remotes`, at most 50);
- the files and time of the patch saved at the last sleep (`saved_patch`);
- the `loss_without_copy` text, so it gives the same warning `/cloud destroy` gives.

It runs as one `fleet.provider().exec` in `machine_env::WORKSPACE_DIR`, with a 60 s limit and no wake or claim. A sleeping or destroying machine counts as not checked. `is_clean()` is true only when checked with nothing found. Add `mod unsaved;` and `pub use` lines in `hub/mod.rs`, which keeps it under 500 lines.

`/cloud destroy`'s own first warning does not change: running this check on the loop would block it.

### The loop side: one destroy path

- **Placing:** in `cloud/placement.rs`, move the body of `place`'s task into `pub(super) async fn place_reported(hub, request, boot, ui, shared, start) -> (bool, String)`. That covers `start_within(START_TIMEOUT, hub.place(..))`, `SetSandboxRemote`, and `failed_starts` for `Start::Member`. `place` calls it, so `/cloud` behaves as before.
- **Destroying:** in `cloud/move_anyway.rs`, move `run`'s middle into `pub(super) async fn destroy_reported(hub, agent, reason, boot, ui, shared, workspace) -> Result<String, String>`. That covers `recall_anyway`, `stale`, `plans` and `SetSandboxRoot`. `run` calls it, so `/cloud destroy` behaves as before.
- **The new file `cloud/replace.rs`:**
  - **The loop checks (`handle_machine_ask`).** `handle_machine_ask(state, ask)` runs on the loop. For a replace, it refuses with a reason in each of these cases:
    - the cloud hub isn't up;
    - `!hub.is_placed(member)`;
    - another owner holds the machine (`foreign_owner`);
    - the member is busy: `state.hub.is_running`, `state.cloud.is_running`, `is_moving` or `status.is_starting`;
    - the member was replaced less than an hour ago;
    - it has no project folder (`place_request` returns nothing).
  - **After the checks.** It takes a `MoveMark`, so no work starts. It does what `place` does before placing (`idle.remove`, `traces.close`) and starts a `ReplaceJob` on its own task.
  - **The job.** The job runs `unsaved_work`. When the check found unsaved work or couldn't read the machine, and `accept_loss` is false, it drops the mark and answers refused with the list. Otherwise:
    - it records the replace for the rate limit and answers that it started;
    - it shows "Machine replaced by COO2: <reason>" in the member's chat and posts it to the channel;
    - it calls `status.begin_start(member)` and opens one console, "Replacing the cloud machine", that follows the start on the member's row;
    - it runs `destroy_reported` with the reason "replaced by <coordinator>: <reason>", then `place_reported(.., Start::Member)`;
    - it closes the console and posts the outcome to the channel;
    - it drops the mark.
  - **Reused paths.** The usual `Ended::Move` and `settle_start` then free the member, or fail it as a failed member start, and start its queued work. That reuses the retry handling members already have.
  - **Status.** For a status ask, the loop gathers what it can read itself: the fleet state, the machine, the disk free from `host_stats` (total minus used, and the sample's time), whether the member is working, and the last replace. A task adds the result of `unsaved_work` (it doubles as whether the shell can be reached) and answers. It changes nothing.
- **A fresh machine starts clean.** It is placed with `place_request(.., clean: true)`, the way a member's first start is: it starts from what is shipped, not from the user's open edits. Identity, records, owed reports and project are kept as with `/cloud destroy` then `/cloud`, because neither step touches the registry or the inbox.
- **Room in `cloud/mod.rs`.** It is at 500 lines. Move `plan_of_model` into `cloud/submit.rs`, which is its only user, and import it, then add `mod replace;` and its `pub(super) use`.

### The channel to the loop, and the rate limit

New file `coordinator_view/machines/desk.rs` holds `MachineDesk`. It keeps an unbounded sender and a receiver that the loop takes once (`take_asks`), and a `HashMap<AgentId, Instant>` of replaces. Its parts:

- **`MachineAsk`:** either `Replace { member, member_name, by, channel_id, reason, accept_loss, reply }` or `Status { member, reply }`. Each reply is a `oneshot`.
- **Rate limit:** `REPLACE_EVERY` is 1 hour. `may_replace(member, now) -> Result<(), Duration>` says how long to wait, and `note_replaced(member, now)` records one.
- **Pure checks, tested table-driven:** `replace_refusal(&ReplaceFacts) -> Option<String>`, where the facts are placed, foreign owner, busy, moving or starting, and the last replace; and `loss_gate(&UnsavedWork, accept_loss) -> Result<(), LossRefusal>`.

`AgentHub` (`subagents/mod.rs`, built in `subagents/setup.rs`) gets the field `machines: MachineDesk`. In `run.rs`, `Waits` gets `machine_asks` from `hub.machines.take_asks()` at the start of `run_loop`, and a new `Arrived::Machine(MachineAsk)` branch calls `cloud::handle_machine_ask`.

The rate limit is kept in memory: an app restart clears it. A replace already under way holds the `MoveMark`, so a second ask during it is refused as busy.

### The tools

New file `coordinator_view/machines/mod.rs` holds the tools.

- **`cloud_replace`:** `{ agent, reason, accept_loss? }`. `agent` takes a code, name or hex, and `reason` must not be empty. A success answers `{started, machine, lost, note}`. A refusal answers `{refused, why, unsaved: {uncommitted, unpushed, saved_at_last_sleep}, checked, note}`, with a note when the machine couldn't be read: "only what the hub fetched at its last sleep is known".
- **`cloud_status`:** `{ agent }`. It answers the state, the machine, whether it can be reached, the free disk, whether the member is working, its last replace, and its unsaved work as read.
- **Scope:** both use a new `inbox::channel_member(hub, coordinator, target)`. It runs `circle` on the caller and returns only a `Relation::Member` of the channel the caller coordinates. So a non-coordinator, a member of another channel, a project agent and the coordinator itself are each refused with a reason.
- **Busy:** checked first with `hub.is_working(member)` and `status.is_starting`, for a quick answer; the loop checks again.
- **Waiting for the loop:** the tool waits up to 3 minutes for the answer. A dropped reply reads as "the app is shutting down".

### Wiring and who gets the tools

- **Names:** `aura-engine-registry/src/definitions.rs` gets `CLOUD_REPLACE_TOOL_NAME` and `CLOUD_STATUS_TOOL_NAME`, both added to `COORDINATOR_TOOLS`.
- **Offered:** `coordinator_view_tool_definitions` appends `machines::definitions()`, and `tool_names` picks them up.
- **Registered:** in `harness/kernel.rs` `register_own_tools`, exported from `event_loop/mod.rs`.
- **Mode gate:** in `aura-agent-kernel/src/policy/check/mode_gate.rs`, `cloud_status` is Read and `cloud_replace` is Spawn, like `queue_requeue`.
- **Prompt:** add one rule to `COORDINATOR_RULES` in `channels/prompt.rs`. When a member's cloud start keeps failing, read `cloud_status`, then `cloud_replace` with a reason. Never pass `accept_loss` without the user's yes.
- **Docs:** update the doc comment of `coordinator_view/mod.rs`; it no longer only reads.

### Visibility

- **Chat:** the member's chat shows "Machine replaced by COO2: <reason>", then the console with each step.
- **Row:** the member's row shows the start's steps while the replace runs, and a failure if the fresh start fails.
- **Channel:** it gets a post by the coordinator mentioning the member when the replace starts, and one with how it ended. These go through a new `channels::chat::post_note(hub, commands, channel_id, author, mentions, text)`, built on `append` and `send_post`.

## Tests, with the fake provider

- **Engine** (`hub/tests/unsaved.rs`, using `adopt_machine_at` and `FakeProvider::on_exec`):
  - a clean workspace is clean;
  - porcelain and log output are read into the two lists;
  - a failed exec is not checked, with the saved-at-sleep files listed.
- **Pure checks** (`coordinator_view/machines/tests.rs`):
  - busy, moving or starting is refused with its reason;
  - a member not placed is refused;
  - the rate limit holds within the hour and frees after it;
  - unsaved work without `accept_loss` is refused with the list, and passes with it;
  - an unreadable machine is refused without `accept_loss`.
- **Tool scope** (same file, with `subagents::tests::fixture`, `create_channel` and `add_member`, and the tool's `execute` with a `ToolContext` caller):
  - a member of another channel is refused;
  - a non-coordinator caller is refused;
  - a busy member is refused before any ask reaches the loop.
- **End to end** (`cloud/replace_tests.rs`): a `CloudHub` over `FakeProvider` with the member's machine adopted, a channel member with an owed report from `assign`, and a clean probe. `ReplaceJob::run` destroys the old machine (`fake.machine(old)` is gone) and asks for a fresh one (a `Create` call). The agent id, registry entry and `inbox.owed_by` stay the same. A second replace inside the hour is refused.
- **Offered** (`channels/tests/create.rs`): the coordinator's tool list gains `cloud_replace` and `cloud_status`; turns of `None` and `rust-engineer` don't have them.
- **Mode gate:** `cloud_status` is Read and `cloud_replace` is Spawn.

## Verify and ship

Run everything from `repos/aura-harness`:

- `cargo fmt --all`;
- `cargo test -p aura-engine-cloud --lib unsaved`;
- `cargo test -p aura-agent-kernel mode_gate`;
- `cargo test -p aura-app --lib` filtered to `coordinator_view`, `cloud::replace` and `channels::tests::create`;
- `cargo clippy -p aura-engine-cloud -p aura-engine-registry -p aura-agent-kernel -p aura-app --all-targets -- -D warnings`;
- `bash scripts/check_file_size.sh`.

`aura-app` builds take longer than one tool call, so run them with `nohup` and poll the log. No dependencies change, so hakari doesn't need running.

Write `repos/aura-harness/changelog.d/coordinator-can-replace-stuck-cloud-mach-rus207.md`. Add a section "## 14. The coordinator replaces a stuck cloud machine" to `docs/software-factory.md`, before "Defaults chosen", with a table of the guardrails. Ship with `git_ship`.

## Answer for COO2 on restarting

Yes. The tools are compiled in: they are registered when the hub builds its kernels, and offered in coordinator turns from `COORDINATOR_TOOLS`. The user has to run a build that has this change and restart the app. The coordinator's turns run on the hub, so no machine needs updating. Until then, `/cloud destroy` twice and then `/cloud` in each member's chat still works for RUS200 and RUS202.

## Defaults chosen

- The fresh machine starts clean, from what is shipped, as a member's own start does. `/cloud` from the user does not.
- The rate limit is kept in memory and cleared when the app restarts.
- The unsaved-work check reads the machine's shell without waking it or claiming its node, within 60 s.
