---
name: Verify the merged kept-machine origin check
overview: RUS666’s implementation is already on origin/main. Verify the existing regression tests locally rather than opening a duplicate change.
created_at: 2026-12-07T19:51:41Z
author: b8ae49cd3ba42d7d50dfa8c0b433e1a91c289b61b1bb92650ba64c6b67046efd
machine: local
todos:
- id: verify-origin
  content: Run the existing kept-origin regression tests on the merged target and report the result.
  status: in_progress
  phase: Local verification
---

# Verify the merged kept-machine origin check

RUS666’s implementation is already on origin/main. Verify the existing regression tests locally rather than opening a duplicate change.

## Todos

- [~] Run the existing kept-origin regression tests on the merged target and report the result.

<!-- end of generated header: edit below -->

## What already landed
Commit `590686c5a` added the origin check and `hub/tests/kept_origin.rs`. Queue merge `a16a6df00` is an ancestor of the verified remote main tip `6a82410bb`.

## Local verification
From `repos/aura-harness` on the current target, run `cargo test -p aura-engine-cloud --lib kept_origin`. Confirm the filter selects tests. No source or changelog change is planned unless verification exposes an outstanding failure.
