---
name: Keep cloud placement when Boxd times out
overview: Treat a failed machine lookup as unknown, not missing. Verify that recovery resumes on the original machine without running or losing its work locally.
created_at: 2026-12-07T19:34:24Z
author: 25982d3d79c0b0eaba8a642e925e5c8d4305872ada475a9927d54d38f4d85d6c
machine: local
todos:
- id: verify
  content: Checked upstream; no equivalent fix found. Requested EXP159’s findings.
  status: completed
  phase: Scope
- id: fix
  content: Preserve placement and work on inconclusive lookups.
  status: completed
  phase: Implementation
- id: tests
  content: Handed to RUS688, who took over this work from checkpoint d09265e3.
  status: cancelled
  phase: Validation
- id: ship
  content: Handed to RUS688, who now owns testing and shipping this fix.
  status: cancelled
  phase: Validation
---

# Keep cloud placement when Boxd times out

Treat a failed machine lookup as unknown, not missing. Verify that recovery resumes on the original machine without running or losing its work locally.

## Todos

- [x] Checked upstream; no equivalent fix found. Requested EXP159’s findings.
- [x] Preserve placement and work on inconclusive lookups.
- [-] Handed to RUS688, who took over this work from checkpoint d09265e3.
- [-] Handed to RUS688, who now owns testing and shipping this fix.

<!-- end of generated header: edit below -->

## Confirm the scope
In the assigned worktree, compare the current upstream target and pending fixes with EXP159’s findings before editing. Skip paths already fixed upstream. Do not modify the shared checkout or use live Boxd machines.

## Separate absence from lookup failure
In `aura-engine-cloud/src/fleet/claim.rs`, `adopt` distinguishes a successful lookup with no machine from a provider error. In `src/hub/lifecycle.rs`, `adopt_placed` currently discards that distinction and removes the placement on either result. Keep the existing cleanup only for confirmed absence of the named machine. For an inconclusive lookup, report the failure, keep the persisted identity and work, and verify the next recovery attempt can rebuild the fleet entry on the same machine. Trace orphan sweeping and work routing so neither can undo that guarantee. Apply the same distinction to other detach paths only where confirmed.

## Exercise recovery locally
Use the cloud crate’s test provider and a temporary placement store to simulate timeout, successful lookup of the original machine, and confirmed absence separately. Assert placement survives across recovery, pending work is retained without duplicate or local execution, and no replacement or destruction occurs. Run the affected crate tests, formatting and Clippy from `repos/aura-harness`.
