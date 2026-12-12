---
name: 'P6a-3c: activate confirm step and hub key self-check'
overview: Add the review-and-confirm step that opens `aura cloud activate`, and make a cloud hub refuse to start when its own boxd key reaches its own machine. Built on RUS872's P6a-3b branch, tested against the fake boxd only.
created_at: 2026-12-12T08:29:25Z
author: 597f53054059bfedc18a901b5c6265dff9510de78573bf1118c28bb689bf8e55
model: claude/claude-opus-5-5
machine: aura-rus878-597f
todos:
- id: merge
  content: Merge RUS872's P6a-3b branch into this branch
  status: pending
- id: roster
  content: OrgRoster trait with boxd and fake implementations
  status: pending
- id: review
  content: Review step, ConfirmExposure, NotConfirmed, wired into activate, plus tests
  status: pending
- id: machine-file
  content: Write the hub machine's name file at hand-over
  status: pending
- id: cli
  content: aura-app activate_with and the aura cloud activate --yes prompt
  status: pending
- id: hub-fence
  content: aura_app::hub_fence start check, wired into hub serve --cloud, plus tests
  status: pending
- id: docs
  content: Update the docs and the changelog
  status: pending
- id: verify
  content: fmt, clippy, tests, file size check, then ship
  status: pending
---

# P6a-3c: activate confirm step and hub key self-check

Add the review-and-confirm step that opens `aura cloud activate`, and make a cloud hub refuse to start when its own boxd key reaches its own machine. Built on RUS872's P6a-3b branch, tested against the fake boxd only.

## Todos

- [ ] Merge RUS872's P6a-3b branch into this branch
- [ ] OrgRoster trait with boxd and fake implementations
- [ ] Review step, ConfirmExposure, NotConfirmed, wired into activate, plus tests
- [ ] Write the hub machine's name file at hand-over
- [ ] aura-app activate_with and the aura cloud activate --yes prompt
- [ ] aura_app::hub_fence start check, wired into hub serve --cloud, plus tests
- [ ] Update the docs and the changelog
- [ ] fmt, clippy, tests, file size check, then ship

<!-- end of generated header: edit below -->

## Context

RUS872's `aura/p6a-3b-aura-cloud-activate-rus872` hasn't landed on main yet, so this branch merges it in and builds on top. Both new pieces live alongside the activation code (`aura-engine-cloud` `hub_host::activate`, `aura-app` `hub_activate`, `aura-cli` `cloud_commands/activate.rs`) and next to the hub's start in `aura-cli` `runner/hub.rs`.

## 1. Review and confirm before activating

- Add an `OrgRoster` trait in `aura-engine-cloud` (`roster.rs`) for boxd's `Whoami` (who the caller is) and `GetOrgMembers` (the org's roster). `BoxdProvider` implements it on the home endpoint, in the org it places machines in. `FakeProvider` implements it with a caller and members a test can set.
- Add a new first step, `ActivationStep::Review`, in `hub_host/activate/review.rs`. `survey` lists the org's members other than the caller, plus every machine the device's key lists that isn't isolated. Private machines are the user's own. Shared ones are marked as possibly the user's, because boxd doesn't say who owns a shared machine. When the survey finds something, the run asks a `ConfirmExposure`. A refusal returns `ActivationError::NotConfirmed` before any machine, key or grant changes. When the survey finds nothing, the run doesn't ask.
- `Activation` gains `roster` and `confirm`. `aura-app` `activate_with` passes them through.
- `aura cloud activate --yes` confirms without a prompt. Without `--yes`, the command prints the list and asks `[y/N]` at a terminal. When stdin isn't a terminal (for example a key piped in), it stops and says to pass `--yes`.

## 2. The hub checks its own key at start

- Activation's hand-over also writes the hub machine's name, on `Exec` stdin, to `HUB_MACHINE_FILE` (`/var/lib/aura-hub/machine`, `0600`, owned by `aura-hub`). That way the hub knows which machine is its own without guessing from the hostname.
- `aura_app::hub_fence::check_own_fence` reads the key file and the machine file and runs the activation's own `check_fence` (`GetVm`, `ListVms`, `Exec true`) with a client acting with that key.
  - With no key file, nothing is checked: the hub places nothing and already says why.
  - With a key but no machine file, the hub refuses and says to run activation again.
  - When the key reaches the machine, the hub refuses with `FENCE_BREACH`.
  - When boxd's answer can't be read as a refusal, the hub refuses too, so it fails closed. systemd restarts it every 5 s, so a boxd outage only delays it.
- `aura hub serve --cloud` runs the check before the session opens. A refusal is logged to `hub.log` and becomes the unit's failure, the same way the other start refusals work.

## 3. Docs and changelog

- `docs/aura-in-the-cloud.md`: a "Built in P6a-3's third entry" paragraph, the steps list gets step 0, the user steps mention `--yes`, the choices are recorded, and the "Not built yet" line is updated. `docs/cloud-isolation.md`: the start check is noted as built.
- A changelog entry in `repos/aura-harness/changelog.d/`.

## Decisions

- The run asks only when the survey finds something, following the doc ("any found are named and the user confirms").
- Shared non-isolated machines are listed too, because boxd doesn't name their owner.
- The hub learns its machine's name from a file written at hand-over, not from its hostname.
- At start the hub refuses when it can't tell whether its key reaches its machine, so it fails closed.
