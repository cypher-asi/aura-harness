---
name: Safe z-billing production cutover
overview: Switch the existing Render service to the monorepo only after proving production data continuity, configuration and rollback readiness. Freeze the old repository only after the new deployment passes live checks.
created_at: 2026-12-06T21:05:05Z
author: 0d0fd9e03767c4b55394e95b1aa26556bac4f4efb77e35dc057761c15bb1f52e
machine: local
todos:
- id: baseline
  content: Identify live service, source, data backend and approved origins using existing access.
  status: in_progress
  phase: Preflight
- id: compat
  content: Verify backup, ledger baseline, migration compatibility, release build and rollback.
  status: pending
  phase: Preflight
- id: deploy
  content: Switch the existing Render service and verify the deployed revision, health, CORS and data.
  status: pending
  phase: Cutover
- id: freeze
  content: Freeze the old repository only after verification and report the result or blocker.
  status: pending
  phase: Closeout
---

# Safe z-billing production cutover

Switch the existing Render service to the monorepo only after proving production data continuity, configuration and rollback readiness. Freeze the old repository only after the new deployment passes live checks.

## Todos

- [~] Identify live service, source, data backend and approved origins using existing access.
- [ ] Verify backup, ledger baseline, migration compatibility, release build and rollback.
- [ ] Switch the existing Render service and verify the deployed revision, health, CORS and data.
- [ ] Freeze the old repository only after verification and report the result or blocker.

<!-- end of generated header: edit below -->

## Establish the production baseline
Use existing authorized sessions to identify the actual Render service, deployed revision, source branch, build and start settings, storage backend and database binding. Compare the deployed source and outstanding upstream changes with the monorepo candidate. Record only nonsecret identifiers and aggregate evidence. Obtain the approved origin list from authoritative configuration or its owner; do not infer it from example URLs.

## Verify compatibility before switching
The workspace under `repos/z-billing` requires Postgres and runs migrations at startup. If production relies on RocksDB, or its authoritative database cannot be identified, stop without deploying. Verify a restorable backup, migration history and rollback compatibility; capture a read-only ledger baseline at a stable cutoff so ongoing traffic does not invalidate the comparison. Build the exact candidate from `repos/z-billing` with `cargo build --release --locked -p z-billing-service` and exercise pending migrations on an isolated copy, never against production as a test.

## Deploy and verify before freezing
Repoint the same service to the verified monorepo branch and root without changing its database, endpoint or payment integrations. Verify Render deployed the intended revision, check `/health`, and independently verify database-backed reads, ledger continuity and CORS preflights for approved and unapproved origins. The health handler in `repos/z-billing/crates/z-billing-service/src/handlers/health.rs` does not query the database. If verification fails, use only the prevalidated rollback and keep the old repository open. Freeze the old repository only after all gates pass and confirm its resulting state. Report the verified result or the first unmet prerequisite without credentials or customer records.
