---
name: Verify old-node checkpointing at archive time
overview: Exercise the existing old-node retry through the coordinator archive guard with real Git worktrees. Fix any gap without treating an unreadable workspace as clean.
created_at: 2026-12-06T16:40:21Z
author: 4c8d79cbd2ccf1f6964af7a6765523add368c08e63cbd435852c167abcc839f7
model: chatgpt/gpt-6.2-astra
machine: aura-rus622-4c8d
todos:
- id: cloud
  content: Verify the provider diagnostic and exercise the real checkpoint retry with clean and unshipped work.
  status: pending
  phase: Regression coverage
- id: archive
  content: Verify coordinator archive after prior failure and safe refusal for a missing VM; fix uncovered gaps.
  status: pending
  phase: Archive behavior
- id: ship
  content: Update docs and changelog, run quality gates, and ship through the merge queue.
  status: pending
  phase: Delivery
---

# Verify old-node checkpointing at archive time

Exercise the existing old-node retry through the coordinator archive guard with real Git worktrees. Fix any gap without treating an unreadable workspace as clean.

## Todos

- [ ] Verify the provider diagnostic and exercise the real checkpoint retry with clean and unshipped work.
- [ ] Verify coordinator archive after prior failure and safe refusal for a missing VM; fix uncovered gaps.
- [ ] Update docs and changelog, run quality gates, and ship through the merge queue.

<!-- end of generated header: edit below -->

## What current main already does
In `crates/engine/aura-engine-cloud/src/hub/checkpoint_aura.rs`, #779 detects the installed CLI's unrecognized-subcommand diagnostic and reruns the command with the hub's cloud build beside the installed binary. The running node doesn't need a restart. In `crates/surface/aura-app/src/event_loop/coordinator_view/members/mod.rs`, `manage_members` guards each archive with a fresh checkpoint. The `checkpoint_failed` field in `checkpoints/book.rs` reports a previous failure; it is not itself an archive veto.

## Prove what the archive guard protects
Extend the existing fake-provider tests in `hub/tests/checkpoint.rs` and the app checkpoint tests. Keep the old CLI's exit-2 response but exercise the side binary's checkpoint logic against a temporary bare origin and clone instead of returning a canned saved SHA. Verify clean, local-only commit, and dirty-file cases without `accept_loss`; inspect the remote recovery ref and its contents before permitting archive. Start from a previous failure and verify the fresh result replaces it. Exercise the missing-VM provider error separately: it must explain the refusal, not trigger an upload or invent a clean workspace. Check the real provider's stdout/stderr handling against the detector, and fix any discrepancy revealed by these tests at the narrowest boundary. Leave the user's local `service.rs` edits alone.

## Verify and ship
Document the retry, compatible-cloud-build prerequisite, and missing-VM behavior in the member checkpoint docs and a harness changelog fragment. Run fmt, Clippy with warnings denied, file-size checks and tests, then ship through the merge queue and verify the outcome before reporting a landing.
