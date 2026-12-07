---
name: Safe local hub update
overview: Use ENG38’s handoff and an agreed maintenance window to update the primary checkout without losing or publishing local work.
created_at: 2026-12-07T03:26:35Z
author: 5fb341b1732bbc42bdde208cb82f4c05ef11f101cfc82d2fd7790156e56684ab
machine: local
todos:
- id: handoff
  content: ENG38’s handoff received. Confirm the deployment target, host operator and quiet window with COO2.
  status: in_progress
  phase: Coordination
- id: recover
  content: Save and test-restore all affected local state privately.
  status: pending
  phase: Preservation
- id: restart
  content: Sync, restart, verify service and report the recovery path.
  status: pending
  phase: Maintenance
---

# Safe local hub update

Use ENG38’s handoff and an agreed maintenance window to update the primary checkout without losing or publishing local work.

## Todos

- [~] ENG38’s handoff received. Confirm the deployment target, host operator and quiet window with COO2.
- [ ] Save and test-restore all affected local state privately.
- [ ] Sync, restart, verify service and report the recovery path.

<!-- end of generated header: edit below -->

## Handoff and restart window
Obtain ENG38’s handoff before operating. Confirm the target commit, primary checkout, supported operator with access to it, current hub health and rollback procedure. Coordinate with COO2 to drain live work and hold new starts through verification. Do not treat silence as clearance or operate on the shared checkout from the agent worktree.

## Preserve the edits before syncing
Have the authorized operator record the original HEAD, index and working-tree state. Save staged, unstaged, binary and untracked changes privately outside the checkout, including any affected ignored files. Restore the snapshot against the original HEAD in a separate local directory and compare file contents, modes and staged state before moving anything aside. Stop on mismatches, concurrent changes or branch divergence. Do not push, discard or automatically reapply conflicts.

## Restart and verify
Fast-forward only to the confirmed revision, then restart via the supported local service manager. Verify the running revision, readiness and a non-mutating hub request before releasing the window. If startup fails, follow the agreed rollback procedure and recheck health. Report the deployed revision, actual health result and verified local recovery path to COO2.
