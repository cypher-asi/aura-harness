---
name: Verify model persistence on current main before VM cleanup
overview: Confirm the pushed fix landed and the current main still routes turns to the model displayed by the picker. Preserve any remaining local work before clearing the VM.
created_at: 2026-12-08T00:16:26Z
author: a1f2d67ac26fdb75c5e21f369b8a1782b0b5070fb1080844c2697459e6bd8506
model: chatgpt/gpt-6.2-astra
machine: aura-rus698-a1f2
todos:
- id: protect
  content: Inspect and preserve any remaining local work.
  status: pending
  phase: Preservation
- id: land
  content: Verify the fix is reachable from current remote main.
  status: pending
  phase: Verification
- id: route
  content: Test routing and restart persistence on main and report cleanup readiness.
  status: pending
  phase: Verification
---

# Verify model persistence on current main before VM cleanup

Confirm the pushed fix landed and the current main still routes turns to the model displayed by the picker. Preserve any remaining local work before clearing the VM.

## Todos

- [ ] Inspect and preserve any remaining local work.
- [ ] Verify the fix is reachable from current remote main.
- [ ] Test routing and restart persistence on main and report cleanup readiness.

<!-- end of generated header: edit below -->

## What is already preserved
The local fix branch and its remote-tracking ref both point to `f092cacd`, which passed the pre-ship check and was pushed. That does not establish that the queue merged it or that no other local work exists.

## Landing and routing checks
Inspect git status, stashes, and local-only commits before switching checkouts. Save any outstanding work remotely and verify the saved revision. Fetch current main and check that `f092cacd` is an ancestor; if not, inspect the queue outcome rather than submitting a duplicate.

Run the `aura-app` model picker, selected-model dispatch, and startup persistence tests in a clean checkout of the verified main revision. Report the exact main SHA and test results. No source changes are expected unless verification finds a regression.
