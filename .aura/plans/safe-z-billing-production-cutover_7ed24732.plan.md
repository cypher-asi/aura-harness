---
name: Safe z-billing production cutover
overview: Switch the existing Render service to the monorepo only after proving production data continuity, configuration and rollback readiness. Freeze the old repository only after the new deployment passes live checks.
created_at: 2026-12-06T21:05:05Z
author: 0d0fd9e03767c4b55394e95b1aa26556bac4f4efb77e35dc057761c15bb1f52e
machine: local
todos:
- id: baseline
  content: 'Baseline cancelled for this attempt: no Render CLI, standard session config or API token found; production binding and origins are unverified.'
  status: cancelled
  phase: Preflight
- id: compat
  content: 'Compatibility checks not run: production baseline and authoritative database unidentified.'
  status: cancelled
  phase: Preflight
- id: deploy
  content: 'Deployment cancelled: continuity and rollback prerequisites not met.'
  status: cancelled
  phase: Cutover
- id: freeze
  content: 'Freeze cancelled: no verified monorepo deployment.'
  status: cancelled
  phase: Closeout
---

# Safe z-billing production cutover

Switch the existing Render service to the monorepo only after proving production data continuity, configuration and rollback readiness. Freeze the old repository only after the new deployment passes live checks.

## Todos

- [-] Baseline cancelled for this attempt: no Render CLI, standard session config or API token found; production binding and origins are unverified.
- [-] Compatibility checks not run: production baseline and authoritative database unidentified.
- [-] Deployment cancelled: continuity and rollback prerequisites not met.
- [-] Freeze cancelled: no verified monorepo deployment.

<!-- end of generated header: edit below -->

## Establish the production baseline
Use existing authorized sessions to identify the actual Render service, deployed revision, source branch, build and start settings, storage backend and database binding. Compare the deployed source and outstanding upstream changes with the monorepo candidate. Record only nonsecret identifiers and aggregate evidence. Obtain the approved origin list from authoritative configuration or its owner; do not infer it from example URLs.

## Verify compatibility before switching
The workspace under `repos/z-billing` requires Postgres and runs migrations at startup. If production relies on RocksDB, or its authoritative database cannot be identified, stop without deploying. Verify a restorable backup, migration history and rollback compatibility; capture a read-only ledger baseline at a stable cutoff so ongoing traffic does not invalidate the comparison. Build the exact candidate from `repos/z-billing` with `cargo build --release --locked -p z-billing-service` and exercise pending migrations on an isolated copy, never against production as a test.

## Deploy and verify before freezing
Repoint the same service to the verified monorepo branch and root without changing its database, endpoint or payment integrations. Verify Render deployed the intended revision, check `/health`, and independently verify database-backed reads, ledger continuity and CORS preflights for approved and unapproved origins. The health handler in `repos/z-billing/crates/z-billing-service/src/handlers/health.rs` does not query the database. If verification fails, use only the prevalidated rollback and keep the old repository open. Freeze the old repository only after all gates pass and confirm its resulting state. Report the verified result or the first unmet prerequisite without credentials or customer records.
