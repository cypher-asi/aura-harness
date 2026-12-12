---
name: Cloud mode with one switch, no flags
overview: Drop AURA_BUILD_SOURCE so every install behaves the same, then make the coordinator's footer switch, flipped to the cloud, make the user's cloud hub itself (with an in-app confirmation, same steps and guarantees as `aura cloud activate`) and move the coordinator onto a cloud machine; flipping back brings it home.
created_at: 2026-12-12T18:06:40Z
author: 2fa51bab99a4aeea40be0bfec88f35a81e2c4f25fd8997041f271a953b1e2fa7
model: claude/claude-opus-5-5
machine: aura-rus880-2fa5
todos:
- id: p1-drop-flag
  content: Remove AURA_BUILD_SOURCE/BuildSource from aura-config, aura-engine-cloud, aura-cli and aura-app; keep an internal request_builds for snapshot tests
  status: pending
  phase: 'Phase 1: no flag'
- id: p1-docs
  content: Update configuration.md, aura-in-the-cloud.md, merge-queue-runner.md and add a changelog.d entry
  status: pending
  phase: 'Phase 1: no flag'
- id: p1-check-ship
  content: fmt, clippy, tests for touched crates; git_ship phase 1
  status: pending
  phase: 'Phase 1: no flag'
- id: p2-core
  content: 'aura-app hub_switch core: DeviceBoxd, HubAccount, check/make, in-app confirmer, fresh-token grants; refactor activate_with onto DeviceBoxd'
  status: pending
  phase: 'Phase 2: the switch'
- id: p2-loop
  content: 'event_loop/cloud/hub_switch.rs: offers, coordinator flip flow, post-move activation console, decline on flip back; BootStage::CloudHub'
  status: pending
  phase: 'Phase 2: the switch'
- id: p2-tests
  content: 'Tests against the fake boxd: first activation, already activated, declined, boxd failure, switch back; loop tests'
  status: pending
  phase: 'Phase 2: the switch'
- id: p2-docs-ship
  content: Docs (aura-in-the-cloud.md P6a, cloud-isolation.md note), changelog, fmt/clippy/tests, git_ship phase 2
  status: pending
  phase: 'Phase 2: the switch'
---

# Cloud mode with one switch, no flags

Drop AURA_BUILD_SOURCE so every install behaves the same, then make the coordinator's footer switch, flipped to the cloud, make the user's cloud hub itself (with an in-app confirmation, same steps and guarantees as `aura cloud activate`) and move the coordinator onto a cloud machine; flipping back brings it home.

## Todos

- [ ] Remove AURA_BUILD_SOURCE/BuildSource from aura-config, aura-engine-cloud, aura-cli and aura-app; keep an internal request_builds for snapshot tests
- [ ] Update configuration.md, aura-in-the-cloud.md, merge-queue-runner.md and add a changelog.d entry
- [ ] fmt, clippy, tests for touched crates; git_ship phase 1
- [ ] aura-app hub_switch core: DeviceBoxd, HubAccount, check/make, in-app confirmer, fresh-token grants; refactor activate_with onto DeviceBoxd
- [ ] event_loop/cloud/hub_switch.rs: offers, coordinator flip flow, post-move activation console, decline on flip back; BootStage::CloudHub
- [ ] Tests against the fake boxd: first activation, already activated, declined, boxd failure, switch back; loop tests
- [ ] Docs (aura-in-the-cloud.md P6a, cloud-isolation.md note), changelog, fmt/clippy/tests, git_ship phase 2

<!-- end of generated header: edit below -->

## What exists today

- `AURA_BUILD_SOURCE` (`aura-config` `cloud/build_source.rs`) already defaults to `cloud`; `local` only turns off the one-time push to the build cache, provider requests and the build provider's start. A typo in it breaks the whole cloud config. The per-machine upload is already the fallback for every miss, so the variable buys nothing a user needs.
- The footer switch sends `UiEvent::SetPlacement`; `event_loop/cloud/placement.rs` moves the agent onto a machine of its own through the laptop's `CloudHub`. Nothing about the user's cloud hub happens there.
- `aura cloud activate` (`aura-app` `hub_activate`, `aura-engine-cloud` `hub_host::activate`) runs review, machine, build, unit, checks, key, fence, hand-over, grant, restart. The review asks through the `ConfirmExposure` trait, so an in-app confirmer can plug in without touching the steps.

## Phase 1: one build, no flag (own PR)

- Remove `AURA_BUILD_SOURCE`, `BuildSource` and `CloudConfig::build_source`. Every install pushes a missing build once, asks the build provider first and starts the provider; the per-machine upload stays the last fallback, as today's default.
- Snapshot tests that must not ask a provider keep an internal `request_builds` setting on `SnapshotSettings` (set from nothing a user sees, true in the app).
- `aura cloud status` stops printing the build source; docs (`configuration.md`, `aura-in-the-cloud.md` §3, P1, P6a steps, §11 rollback, C22, `merge-queue-runner.md`) say builds always come from the cloud with the upload as fallback.

## Phase 2: the switch makes the hub (own PR)

### Core, testable against the fake boxd: `aura-app` `hub_switch`

- `DeviceBoxd`: the device's boxd as trait objects (`VmProvider`, `OrgRoster`, `ApiKeys`, `KeyReach`), built from the device's own config (`BoxdProvider`) or from `FakeProvider` in tests. `hub_activate::activate_with` uses it too, so the CLI and the switch share one path.
- `HubAccount`: the user's hub as aura-api has it (`GET /v1/hub`). Ready means a row in state `active` naming a machine. An `activating` row (a run that stopped part way) is finished by running activation again.
- `HubSwitch::check` (read only): ready, or an `Offer` with the review's survey (`Whoami`, `GetOrgMembers`, `ListVms`).
- `HubSwitch::make(confirmed)`: checks the account again (ready means nothing to do), then runs `activate` with an in-app confirmer that accepts only what the user was shown: anything new boxd names stops the run with `NotConfirmed` before anything is made.
- In the app, grants and lookups take a fresh zID token per call (`AuthManager::zid_access_token(330)`), so a long build step can't age the sign-in past aura-api's 10-minute grant limit.

### The loop: `event_loop/cloud/hub_switch.rs`

- Only a channel coordinator's switch, on a laptop (local) hub, and only to the cloud, goes through this; members and every other caller of `handle_set_placement` keep today's behaviour.
- First flip: look up the hub (bounded, 10 s). Ready: the coordinator moves as today. Not ready: nothing moves, the switch goes back, and the coordinator's chat shows the offer (what a cloud hub is, its monthly cost, and the review's list), ending "Flip the switch to the cloud again within 10 minutes to make it. Anything else makes nothing." The survey runs off the loop.
- Second flip within 10 minutes: the coordinator moves as today, then, once its move succeeded, a console "Making your cloud hub" in its chat runs activation, one line per step, ending with `describe`'s summary or the step that stopped and why. The coordinator is no longer held as moving while the hub is made.
- Flipping back to "Run on this machine": the coordinator comes home as today; a pending offer is dropped (declined) and the hub, if any, is left running for the user's other channels.
- No zID sign-in: the switch refuses as cloud already does ("Sign in with zID to use cloud"); with `AURA_CLOUD_REQUIRE_ZID=0` (development only) and no sign-in, the coordinator moves without the hub step.
- `aura-engine-cloud` gets `BootStage::CloudHub` ("Making your cloud hub") for the console.

### Tests

- `hub_switch` against `FakeProvider` with a fake account and fake grants: first activation (offer, then make: hub machine private and isolated, key handed over, grant made), already activated (no survey, no Exec, nothing made), declined (an offer never confirmed makes nothing; a confirmed offer that boxd now exceeds stops before the machine), boxd failure (survey refused, and `CreateVm` refused, each says why and makes no grant), switch back (offers are dropped on decline; after a hub exists, a recall touches nothing on the hub machine).
- Loop tests: a coordinator flip with no hub moves nothing and shows the offer; a second flip within the window moves; a flip back drops the offer; a member's flip is unchanged.

## Decisions

- In-app confirmation is "flip again within 10 minutes", the pattern `/local force`, `/cloud destroy` and Replace already use, rather than a new dialog type in both front ends. The offer is always shown on first activation from the switch, even when the review names nobody, because the switch creates an always-on paid machine and a stray click mustn't.
- The coordinator moves before the hub is made, because activation needs this install's id and the adopted cloud build, which the move's own placement writes. A move that fails makes no hub.
- Flipping back doesn't stop or revoke the hub: it is per user, not per channel; `/cloud revoke-hub` ends it.
- What the switch can't do yet: the channel itself (its history, todos and inbox) is still coordinated by the laptop's hub; carrying it to the cloud hub is P9 (`aura cloud move`), and attaching the desktop to the cloud hub needs its door and discovery. The report says so.
