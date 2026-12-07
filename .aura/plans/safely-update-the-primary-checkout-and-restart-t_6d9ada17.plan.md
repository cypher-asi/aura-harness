---
name: Safely update the primary checkout and restart the hub
overview: Use only an authorized primary-checkout maintenance surface and the hub’s graceful restart control. Never substitute the agent worktree or interrupt live work.
created_at: 2026-12-06T21:05:07Z
author: 9cef1e9794d5bcea51f9da16250abeb2651ad3a6930f47358d78fa280c70a65b
machine: local
todos:
- id: access
  content: Identified primary checkout via .git; shared checkout must be left alone and no primary maintenance tool is exposed.
  status: completed
  phase: Preflight
- id: stash
  content: 'Cancelled: no authorized primary checkout access to inventory or stash edits.'
  status: cancelled
  phase: Update
- id: update
  content: 'Cancelled: no verified primary stash; must not advance main.'
  status: cancelled
  phase: Update
- id: restart
  content: Reported primary-checkout access blocker; no restart attempted.
  status: completed
  phase: Runtime
---

# Safely update the primary checkout and restart the hub

Use only an authorized primary-checkout maintenance surface and the hub’s graceful restart control. Never substitute the agent worktree or interrupt live work.

## Todos

- [x] Identified primary checkout via .git; shared checkout must be left alone and no primary maintenance tool is exposed.
- [-] Cancelled: no authorized primary checkout access to inventory or stash edits.
- [-] Cancelled: no verified primary stash; must not advance main.
- [x] Reported primary-checkout access blocker; no restart attempted.

<!-- end of generated header: edit below -->

## Confirm the maintenance boundary
The agent checkout is not the primary checkout. Identify the primary path and `main` revision with `git worktree list --porcelain`. The channel leaves the shared checkout alone: proceed only through a supported surface authorized to manage it. If none is accessible, stop and report the exact blocker without changing either checkout.

## Preserve edits before advancing main
Coordinate a quiet maintenance window with COO2. In the primary checkout, verify `main`, its upstream, and the absence of an in-progress Git operation. Fetch the upstream and verify the old tip is its ancestor. Inventory staged, unstaged and untracked edits. Preserve them in a named stash including untracked files, labeled `COO2-a33586a4b5e8-pre-hub-update`. Verify its object ID, base, index and worktree contents against the inventory; check the checkout is clean. Leave the stash intact. Fast-forward only to the inspected revision using `git merge --ff-only` and verify HEAD. Stop on any mismatch, concurrent edit or ignored-file collision; never reset or clean.

## Restart and verify the running build
Confirm the running instance and supported graceful restart control before stopping anything. Coordinate checkpointing with active workers. Use the supported restart only if it rebuilds or launches the verified revision and preserves work; do not kill processes or substitute a queue-runner restart. Verify hub health and tie the new running executable to the updated build. Report the stash reference and object ID, primary HEAD and runtime evidence, or the first unverified step and its blocker.
