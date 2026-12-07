---
name: Verify RUS661 runner liveness without duplicating its PR
overview: Compare the existing runner-liveness implementation with the upstream target and RUS661’s PR. Keep the worktree unchanged unless a requirement is missing from both.
created_at: 2026-12-07T19:43:13Z
author: e081a3fd02dc3d53201de0aae19da054cc3a1df55a3221a9f1429fae243fea8b
machine: local
todos:
- id: compare
  content: 'Verified merged PR #852 (106f3c173), queue merge 53029b7af on origin/main, no review threads.'
  status: completed
  phase: Verification
- id: verify
  content: Verify liveness behavior with the existing focused tests.
  status: in_progress
  phase: Verification
- id: finish
  content: Fix only a demonstrated gap locally and report the evidence.
  status: pending
  phase: Completion
---

# Verify RUS661 runner liveness without duplicating its PR

Compare the existing runner-liveness implementation with the upstream target and RUS661’s PR. Keep the worktree unchanged unless a requirement is missing from both.

## Todos

- [x] Verified merged PR #852 (106f3c173), queue merge 53029b7af on origin/main, no review threads.
- [~] Verify liveness behavior with the existing focused tests.
- [ ] Fix only a demonstrated gap locally and report the evidence.

<!-- end of generated header: edit below -->

## What already exists
The checkout contains the RUS661 changelog, runner heartbeat classification in `repos/aura-harness/crates/exec/aura-exec-merge-queue/src/live/pulse.rs`, and status tests under `repos/aura-harness/crates/ui/aura-ui/src/events/views/merge_live/state/tests.rs`. Their presence establishes that a fresh implementation would duplicate work, but not whether the PR has landed.

## How to determine what remains
Identify the PR head and upstream target by SHA. Check ancestry and compare the affected paths directly so a squash merge is recognized. Compare the PR description and unresolved review findings with the code and tests for quiet working checks, idle checks, dead runners, and legacy runs without heartbeats.

## Local completion criteria
Run focused tests against the revision being reported. If upstream or the existing PR already covers the requirements, report its status and test results without a patch. For a confirmed gap only, add a regression test and the smallest fix in the isolated worktree. Do not push or open another PR.
