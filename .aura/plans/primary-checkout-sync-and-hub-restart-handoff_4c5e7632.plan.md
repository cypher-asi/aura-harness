---
name: Primary checkout sync and hub restart handoff
overview: Only an operator authorized to modify the shared checkout and push main can perform this assignment. Do not substitute an agent worktree or a merge-queue submission.
created_at: 2026-12-07T00:22:43Z
author: 372aa70f143b25a7cccd27cf5b3e065de645a38fc62881001eec96bca2bda4fe
machine: local
todos:
- id: handoff
  content: 'Route to an operator with primary-checkout access (requested via COO2 in #aura; awaiting assignment).'
  status: in_progress
  phase: Handoff
- id: sync
  content: Commit, merge, push and verify clean matching main.
  status: pending
  phase: Operator
- id: hub
  content: Update and restart the hub only if safe, then verify health.
  status: pending
  phase: Operator
---

# Primary checkout sync and hub restart handoff

Only an operator authorized to modify the shared checkout and push main can perform this assignment. Do not substitute an agent worktree or a merge-queue submission.

## Todos

- [~] Route to an operator with primary-checkout access (requested via COO2 in #aura; awaiting assignment).
- [ ] Commit, merge, push and verify clean matching main.
- [ ] Update and restart the hub only if safe, then verify health.

<!-- end of generated header: edit below -->

## Primary checkout verification
The operator should confirm the checkout path and branch, review all pending changes for credentials before staging, then commit the reviewed changes. Pull remote main with a merge that preserves both histories. Stop on ambiguous conflicts or suspected secrets. Push normally; if rejected, reconcile rather than force.

## Restart gate
Verify empty porcelain status and compare local HEAD with the live remote main SHA. Report that Git result separately. Only then use the documented local hub update procedure if the service, restart window and recovery path are known; verify health afterward.
