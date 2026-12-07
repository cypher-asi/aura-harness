---
name: Verify runner liveness against the remote target
overview: Recover the prior work by commit and verify it on the cloud machine. Ship only a demonstrated gap; do not contact local members or restart a live runner.
created_at: 2026-12-07T20:25:42Z
author: 5e9793223cca9e32b6a173ae9ef847ff1ba99eaa3bb6da7b4ed501553a8fcb90
model: chatgpt/gpt-6.2-astra
machine: aura-rus684-5e97
todos:
- id: identify
  content: Match the remote handoff to a commit and compare it with the queue target.
  status: pending
  phase: Cloud verification
- id: verify
  content: Run the relevant regression tests on the target and isolate any missing behavior.
  status: pending
  phase: Cloud verification
- id: finish
  content: Report the verified target or ship the tested delta through the queue.
  status: pending
  phase: Disposition
---

# Verify runner liveness against the remote target

Recover the prior work by commit and verify it on the cloud machine. Ship only a demonstrated gap; do not contact local members or restart a live runner.

## Todos

- [ ] Match the remote handoff to a commit and compare it with the queue target.
- [ ] Run the relevant regression tests on the target and isolate any missing behavior.
- [ ] Report the verified target or ship the tested delta through the queue.

<!-- end of generated header: edit below -->

## Identify the handoff
Read the runner handoff and match its branch or commit to the remote queue target. The machine watchdog plan in `.aura/plans/machine-watchdog-restarts-a-runner-whose-lease-r_2899c66e.plan.md` is historical context, not evidence that its tasks remain open. Compare remote trees as well as commit ancestry so a squash merge is not mistaken for missing work.

## Verify before shipping
Use the handoff's acceptance cases to select tests. If the handoff concerns lease renewal, verify that a healthy renewal does not request a restart and that a stalled renewal does, using the existing watchdog tests without disturbing a deployed runner. If the target already passes, report its SHA and results without a duplicate PR. Otherwise port only the missing behavior and regression test, run the affected crate checks, and submit the fix through the queue. If the handoff cannot be identified, report that rather than shipping a speculative change.
