---
name: Coordinator placement override for assign
overview: Add an optional `placement` field (`local` or `cloud`) to the coordinator's `assign` tool, so one new member can run somewhere other than the channel default. The choice is saved on the member's row so it holds across later work and restarts. Leaving it out keeps today's behaviour.
created_at: 2026-12-02T05:22:15Z
author: 9df3164270e3c6aa26ec0bbfb15ebd2482cd640aae88c15ef091fb52d14ddac6
model: claude/claude-opus-5-5
machine: aura-rus219-9df3
todos:
- id: member-record
  content: Add optional placement to MemberRecord, fix constructors, add encoding round-trip test
  status: pending
- id: load-cloud
  content: Make load_cloud honour per-member placement over the channel default
  status: pending
- id: add-agent
  content: Add add_agent_placed in join.rs with project refusal for cloud; keep add_agent wrapper
  status: pending
- id: cloud-seam
  content: Add inbox/placement.rs cloud check and AgentHub cloud_refusal seam
  status: pending
- id: assign-args
  content: Add placement to AssignArgs, refuse with `to`, check cloud before starting, note placement in reply
  status: pending
- id: schema
  content: Describe placement in assign tool description and schema
  status: pending
- id: start-note
  content: Reword failed_start_note to be per-member and update its test
  status: pending
- id: tests
  content: 'Add placement_overrides tests: both overrides, default, refusals, schema'
  status: pending
- id: verify
  content: fmt, clippy, tests for aura-store-db/shadow/aura-app, file-size check
  status: pending
- id: ship
  content: Write changelog.d entry and git_ship
  status: pending
---

# Coordinator placement override for assign

Add an optional `placement` field (`local` or `cloud`) to the coordinator's `assign` tool, so one new member can run somewhere other than the channel default. The choice is saved on the member's row so it holds across later work and restarts. Leaving it out keeps today's behaviour.

## Todos

- [ ] Add optional placement to MemberRecord, fix constructors, add encoding round-trip test
- [ ] Make load_cloud honour per-member placement over the channel default
- [ ] Add add_agent_placed in join.rs with project refusal for cloud; keep add_agent wrapper
- [ ] Add inbox/placement.rs cloud check and AgentHub cloud_refusal seam
- [ ] Add placement to AssignArgs, refuse with `to`, check cloud before starting, note placement in reply
- [ ] Describe placement in assign tool description and schema
- [ ] Reword failed_start_note to be per-member and update its test
- [ ] Add placement_overrides tests: both overrides, default, refusals, schema
- [ ] fmt, clippy, tests for aura-store-db/shadow/aura-app, file-size check
- [ ] Write changelog.d entry and git_ship

<!-- end of generated header: edit below -->

## How placement works today

A channel's placement lives on its `ChannelRecord` (`placement: ChannelPlacement`, which is `Local` or `Cloud`, in `crates/store/aura-store-db/src/channels/types.rs`). When the coordinator calls `assign` with `agent`, `inbox/assignments.rs` runs `start_member`, which calls `channels::add_agent` in `event_loop/channels/join.rs`. That function reads the channel's placement and does one of two things:

- In a local channel it gives the member its own worktree (`give_own_folder`).
- In a cloud channel it adds the member to `AgentHub::cloud_starts` and `AgentHub::cloud_members`.

Everything after that follows those two in-memory sets, not the channel record: `submit.rs`, `messages::deliver`, `member_start::retry_start`, stalls, troubles and saved state. `cloud_status` and `cloud_replace` check whether the member really sits on a machine (`hub.is_placed`). So once the sets are right, later work already goes where the member runs. That covers a fix sent with `to`, a `fresh` restart, `cloud_status` and `cloud_replace`.

The one gap is a restart. `channels/load.rs::load_cloud` rebuilds `cloud_members` from each channel's current placement, so an override would be lost when the app restarts. The fix is to save the member's own placement on its `MemberRecord`.

## Phase 1: Save a member's placement

- Add `placement: Option<ChannelPlacement>` to `MemberRecord`, with `#[serde(default, skip_serializing_if = "Option::is_none")]`. `None` means "follow the channel", so old rows read exactly as before. The JSON on disk stays backward compatible.
- Update the places that build a `MemberRecord` to pass `placement: None`: `aura-store-db` (`store.rs` and test support), the `aura-store-shadow` tests, and `join.rs::join_parent_channel`.
- Add a round-trip test to `aura-store-db/src/channels/tests/encoding.rs`. A row without the field reads as `None`, and `Some(Cloud)` and `Some(Local)` survive a round trip.
- In `load_cloud`, go through every channel, not only cloud ones. A member counts as cloud when `member.placement.unwrap_or(channel.placement) == Cloud`. Keep skipping planners and roles that aren't agents.
- Update the doc comments on `ChannelRecord::placement` and `ChannelPlacement` to say this is the default for new members.

## Phase 2: Let add_agent take a placement

- Add `add_agent_placed(hub, coordinator, definition, chosen: Option<ChannelPlacement>)` in `join.rs`. The existing `add_agent(hub, coordinator, definition)` becomes a thin wrapper that passes `None`, so the planner and the many test callers don't change.
- Inside it, the effective placement is `chosen.unwrap_or(channel.placement)`. That decides the worktree (local only) and whether the member joins `cloud_starts` and `cloud_members`. `chosen` is written to the member row.
- When `chosen == Some(Cloud)` and the channel has no known project (`has_known_project`), refuse with an error before anything is registered. The message says a cloud machine has nothing to start from without a project, and suggests leaving `placement` out or giving the channel a project.
- Move the in-memory bookkeeping after registration into a helper, so the function stays under the 50-line clippy limit.

## Phase 3: The assign option and its refusals

The option is called `placement`, and it takes `"local"` or `"cloud"`. It reuses `ChannelPlacement`, whose serde names are already snake_case.

- Add `#[serde(default)] pub placement: Option<ChannelPlacement>` to `AssignArgs` in `inbox/assignments.rs`. The test literals that build every field need `placement: None` added; the compiler will list them.
- `placement` only applies to a new member. If it comes with `to`, refuse clearly: the member keeps running where it is, so either leave `placement` out or start a new member with `agent`. Silently ignoring it is not an option.
- Add a new module `inbox/placement.rs` with the cloud check:
  - `type CloudRefusal = fn() -> Option<String>`.
  - `configured_cloud_refusal()` is the real check. It returns `None` when `integrations::cloud::cloud_configured()` is true, or when `CloudConfig::reload()` with the stored key `is_configured()`, which is the same test `ensure_hub` uses. Otherwise it returns `aura_config::MISSING_CREDENTIAL_NOTICE`. It runs on `spawn_blocking`, because the reload does file IO.
- Add a field to `AgentHub` in `subagents/mod.rs` and `setup.rs`: `pub(crate) cloud_refusal: Mutex<CloudRefusal>`, set by default to the real check. It is marked `#[doc(hidden)]` as a seam, so tests don't depend on the machine's environment. This follows the repo rule against test-only features.
- `start_member` gets the chosen placement. For `Some(Cloud)` it runs the cloud check first, and returns `assign: can't start a member on a cloud machine: <why>` when the check refuses. Only then does it call `add_agent_placed`. `Some(Local)` is never refused, because this computer is always there.
- When `placement` is given, the success message adds one sentence naming where the member runs, for example "It runs on a cloud machine of its own, not the channel's default." Without the option, the message stays exactly as it is now.
- Change `failed_start_note` in `cloud/member_start.rs` from "This channel's agents run only in the cloud" to "This member runs only in the cloud". The old wording is wrong for a cloud member of a local channel. Update its unit test; the text still contains "only in the cloud".

## Phase 4: The tool description

In `subagents/task_tool.rs`, `assign_tool_definition` and `assign_tool_schema` change as follows:

- The description gets a sentence: a new member runs where the channel's setting says. Set `placement` to `cloud` for heavy or long work that should have a machine of its own in a local channel. Set it to `local` for work that needs this computer's files, tools or sign-ins in a cloud channel. The member keeps running there for later work.
- The schema gets `"placement": {"type": "string", "enum": ["local", "cloud"], ...}`. Its description says to leave it out to follow the channel, that it is only for a new member started with `agent`, and that it is refused when that kind can't be used.

## Tests

Add a new file `event_loop/tests/placement_overrides.rs`, registered in `tests/mod.rs`. It uses the loop fixture, `support::open_project` and `assign`. The cloud seam is set to "available" or "refused" in each test.

- **Cloud member in a local channel.** The member is in `cloud_starts` and `cloud_members`, and its row says `Some(Cloud)`. A later `to` fix keeps it a cloud member. `load_channels` (a restart) still lists it as cloud. When its assignment is delivered, nothing runs on this computer: the fixture has no boxd key, so it fails with "Could not start on a cloud machine", as the existing cloud tests do.
- **Local member in a cloud channel.** The member is in neither set, its row says `Some(Local)`, `load_channels` leaves it out of the cloud set, and when its assignment is delivered it works here.
- **Default.** With no `placement`, the member follows the channel both ways, and its row says `None`.
- **Refusals.** Cloud with the seam refusing gives the missing-credential reason. Cloud in a channel with no project is refused. `placement` together with `to` is refused. In each case no agent is registered.
- **Schema.** `assign_tool_definition` offers `placement` with the enum `local` and `cloud`, and the description mentions it.

The existing `cloud_members`, `withdrawn_work` and `assignments` tests cover the default and must still pass.

## Finishing

- Run `cargo fmt`, then `cargo clippy --workspace --all-targets -- -D warnings`. Run `cargo test -p aura-store-db`, `cargo test -p aura-store-shadow` and `cargo test -p aura-app`. Run `bash scripts/check_file_size.sh`. All commands run from `repos/aura-harness`.
- Add a changelog entry at `repos/aura-harness/changelog.d/coordinator-can-override-cloud-local-pla-rus219.md`.
- Ship with `git_ship`. Stay out of `crates/ui/`.

## What could go wrong

- **Files near the size limit.** `inbox/assignments.rs` has 346 lines, `task_tool.rs` 345 and `join.rs` 254. The new logic goes into `inbox/placement.rs` to keep them under 500.
- **The user's own `/cloud` moves.** These are tracked by cloud state, not `cloud_members`, so they don't change.
- **Changing a channel's placement later.** A member with an explicit override keeps it across restarts. Members started without one still follow the channel, as before.
