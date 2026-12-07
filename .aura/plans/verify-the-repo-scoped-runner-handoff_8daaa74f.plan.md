---
name: Verify the repo-scoped runner handoff
overview: Use the existing hub’s per-repository Stop action, not a second queue processor. No source or worktree changes are needed.
created_at: 2026-12-07T19:54:34Z
author: f208fa039e87c86c6fd35e09f3ed465910e736446c0e2f661dcb588be19aabfc
machine: local
todos:
- id: handoff
  content: Use the owning hub’s repo-specific Stop control if accessible; otherwise report the exact operator action.
  status: completed
- id: verify
  content: Distinguish confirmed local takeover from an unverified handoff.
  status: completed
---

# Verify the repo-scoped runner handoff

Use the existing hub’s per-repository Stop action, not a second queue processor. No source or worktree changes are needed.

## Todos

- [x] Use the owning hub’s repo-specific Stop control if accessible; otherwise report the exact operator action.
- [x] Distinguish confirmed local takeover from an unverified handoff.

<!-- end of generated header: edit below -->

## Handoff through the existing hub
`repos/aura-harness/docs/merge-queue-runner.md` lines 62–71 identify the repo-specific control in AGENTS. Select the matching `merge-runner` instance and choose Stop. The hub coordinates lease release and local takeover. Do not use `/cloud stop-runner`, which applies to every repo.

## Verify before reporting success
Check the repository in QUEUE for local landing. If it still reports waiting, leave the lease alone. If the owning hub’s controls are not available in this session, report the single operator action rather than launching a new hub or processor.
