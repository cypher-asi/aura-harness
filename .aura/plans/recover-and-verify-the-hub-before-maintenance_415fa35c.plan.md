---
name: Recover and verify the hub before maintenance
overview: 'Treat ENG49’s report as the last known state: no sync, no restart and no verified backup. This is a host operation, not a repository change.'
created_at: 2026-12-07T03:35:01Z
author: 261b67908fabea10fb12b159c1985a0afb2dda368cb60646249f215da5ba7fad
machine: local
todos:
- id: handoff
  content: ENG38/ENG49 handoff recovered. Confirm the reported checkout and /restart launcher against the live process and data directory.
  status: in_progress
  phase: Discovery
- id: recover
  content: Verify a private restore and rollback path before updating anything.
  status: pending
  phase: Recovery
- id: cutover
  content: Cut over only when drained, then verify running revision and health or report the host blocker.
  status: pending
  phase: Maintenance
---

# Recover and verify the hub before maintenance

Treat ENG49’s report as the last known state: no sync, no restart and no verified backup. This is a host operation, not a repository change.

## Todos

- [~] ENG38/ENG49 handoff recovered. Confirm the reported checkout and /restart launcher against the live process and data directory.
- [ ] Verify a private restore and rollback path before updating anything.
- [ ] Cut over only when drained, then verify running revision and health or report the host blocker.

<!-- end of generated header: edit below -->

## Establish which checkout is live
Recover the handoff from ENG49, or from COO2’s copy of ENG38’s report. Confirm the target revision, conflicting paths, launch method and data directory against the running hub. The assigned agent worktree is not the live checkout. Do not use its HEAD as evidence of what is running, or bypass its access boundary.

## Protect local work
Use an authorized host session. Record the current executable and revision for rollback. Capture staged, unstaged, unmerged and untracked work, including any relevant ignored files, in owner-only storage outside the checkout; never publish the diffs. Restore to a separate private directory and compare file contents, paths, modes and index state against the source. Stop on any mismatch or unknown conflict disposition.

## Update without interrupting work
Prepare the intended build separately from the dirty checkout. Confirm with the coordinator that new work is held and active turns, builds and queue operations have drained. Recheck immediately before cutover. Use the existing launch configuration and data directory. Verify the running executable against the target build and check hub readiness, worker reconnection and queue service before resuming dispatch. On failure use the verified rollback path.

## If the host is unavailable
Ask the user to open a local operator session on the machine running Aura, outside the agent worktree, with access to the live checkout, private backup storage and the hub launcher. Leave the hub running until recovery and idle checks pass. Report the first unmet prerequisite; do not ship a branch.
