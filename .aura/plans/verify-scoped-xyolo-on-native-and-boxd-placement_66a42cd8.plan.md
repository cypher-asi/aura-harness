---
name: Verify scoped XYOLO on native and boxd placements
overview: Run the docs/xyolo-verification.md checklist on the placements reachable from this cloud agent, establish whether the boxd integration key can reach the test, and update the doc to use the integration's key.
created_at: 2026-12-09T01:55:45Z
author: debba8e6159648c4c0967d34ebfa8ec2675fed492a3218d40f6104b78760d6fa
model: claude/claude-opus-5-5
machine: aura-eng142-debb
todos:
- id: build
  content: Build aura from main and write the scripted model stub and pty/sign driver
  status: pending
- id: guest
  content: Run checklist steps 1-6 directly on this boxd guest as a dedicated runner user
  status: pending
- id: native
  content: Run checklist steps 1-6 in a fresh disposable container (local execution)
  status: pending
- id: fixture
  content: Run the three guest library tests in this guest
  status: pending
- id: cleanup
  content: Remove users, keys, fixtures and containers; confirm
  status: pending
- id: doc
  content: Update docs/xyolo-verification.md for the integration key and evidence; changelog; ship
  status: pending
---

# Verify scoped XYOLO on native and boxd placements

Run the docs/xyolo-verification.md checklist on the placements reachable from this cloud agent, establish whether the boxd integration key can reach the test, and update the doc to use the integration's key.

## Todos

- [ ] Build aura from main and write the scripted model stub and pty/sign driver
- [ ] Run checklist steps 1-6 directly on this boxd guest as a dedicated runner user
- [ ] Run checklist steps 1-6 in a fresh disposable container (local execution)
- [ ] Run the three guest library tests in this guest
- [ ] Remove users, keys, fixtures and containers; confirm
- [ ] Update docs/xyolo-verification.md for the integration key and evidence; changelog; ship

<!-- end of generated header: edit below -->

## Findings so far

- The boxd integration key cannot reach a cloud machine as-is: boxd's manifest is `CloudDelivery::Never`, it has no tools (`cloud_tools` is `Never`, unlike Runpod's `OnHub`), `machine_env.rs` strips every `BOXD_*` variable, and `spawn_agent` from a cloud agent runs the child on the same node, so nothing on this VM can create a fresh boxd VM.
- This agent's own machine is a boxd guest (Ubuntu 24.04, sudo, Docker).

## Approach

- Build `aura` from main (7afda11ddd).
- Model calls go to a scripted local Anthropic-compatible stub (`AURA_LOCAL_MODEL_URL`), so each tool call is exact, the offered tool list is logged, and a denied launch can be proven to make zero model requests. No credentials are used.
- Use a disposable Ed25519 test key, held by a separate account from the dedicated non-root runner account, enrolled at `/etc/aura/xyolo/<uid>.pub` only for the test.
- A Python pty driver supplies the controlling terminal and signs the exact challenge bytes.
- Placement A (boxd guest): run the CLI directly on this boxd VM as the dedicated runner user.
- Placement B (native, local execution): run the same checklist in a fresh disposable Docker container (no mounts) on this VM. A real native placement on the user's own Linux computer through the app is only available to the user.
- Also run the three guest library tests the owner-run fixture would run, directly in this guest.
- Remove every fixture, user, key and container afterwards.

## Decisions

- The owner-run fresh-VM fixture runs on the hub's machine, where the key lives. The doc will say to use the integration's boxd key and that no separate key or test org is needed.
- The smallest change that would let a cloud agent run it would be a boxd `OnHub` tool. It is not built here.
