---
name: Recover the local merge runner
overview: Identify which process owns q1389, transfer processing safely if needed, and verify recovery against that same entry.
created_at: 2026-12-07T19:39:56Z
author: b4492cb21adee5b0795cb48da80c0afe994f9708dbe3046e06fc1e8092e75fd1
machine: local
todos:
- id: diagnose
  content: 'Live diagnosis blocked: no hub process snapshot or authoritative journal and lease available.'
  status: cancelled
  phase: Diagnosis
- id: restore
  content: 'No handoff attempted: the current landing owner could not be established.'
  status: cancelled
  phase: Recovery
- id: verify
  content: No local execution or queue-health verification possible without live access.
  status: cancelled
  phase: Verification
---

# Recover the local merge runner

Identify which process owns q1389, transfer processing safely if needed, and verify recovery against that same entry.

## Todos

- [-] Live diagnosis blocked: no hub process snapshot or authoritative journal and lease available.
- [-] No handoff attempted: the current landing owner could not be established.
- [-] No local execution or queue-health verification possible without live access.

<!-- end of generated header: edit below -->

## Identify the active owner
The coordinator saw q1389 stuck in test on `aura-queue-8ca31cee`. A stale test heartbeat is not proof the landing lease expired. Inspect the running hub's version, launcher, effective runner settings, queue journal, lease and recent errors without printing credentials. Record entry IDs, order, heads and the last q1389 check output before changing anything.

## Recover without replacing the queue
`repos/aura-harness/crates/config/aura-config/src/cloud/queue_runner.rs` defines `AURA_QUEUE_RUNNER=0` for hub processing. Confirm that the installed binary and effective channel configuration honor this switch. If already local, diagnose the stalled process instead. Use the supported handoff and existing journal, taking the lease only through normal fencing. Apply the minimum reversible launcher or service change; do not reset a checkout, rewrite the journal or change `.aura/merge-queue.toml`. If safe ownership cannot be established, report that blocker rather than starting a second writer.

## Verify the existing entry
Correlate a local processor claim with q1389's head, a real check subprocess and fresh output. Observe its terminal result and compare queue entries, order and hold status with the baseline. Distinguish a genuine check failure from a runner outage; record any unresolved blocker and how to reverse the operational change.
