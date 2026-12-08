---
name: Verify billing cutover prerequisites
overview: Extend the existing billing checklist with a source-backed caller inventory, isolated evidence, and precise access requests. No production service or configuration changes are in scope.
created_at: 2026-12-07T03:21:58Z
author: 3d700f4eefc17c49a7912fadd07a37c8339a3932b69396a07b13e7218fc58f4f
model: chatgpt/gpt-6.2-astra
machine: aura-eng48-3d70
todos:
- id: inventory
  content: Reconcile owner handoffs and document a source-backed caller inventory.
  status: pending
  phase: Evidence
- id: fixtures
  content: Run available isolated checks and distinguish fixture results from open environment gates.
  status: pending
  phase: Evidence
- id: handoff
  content: Record recovery evidence, access requests and unchanged hold in the billing handoff.
  status: pending
  phase: Report
---

# Verify billing cutover prerequisites

Extend the existing billing checklist with a source-backed caller inventory, isolated evidence, and precise access requests. No production service or configuration changes are in scope.

## Todos

- [ ] Reconcile owner handoffs and document a source-backed caller inventory.
- [ ] Run available isolated checks and distinguish fixture results from open environment gates.
- [ ] Record recovery evidence, access requests and unchanged hold in the billing handoff.

<!-- end of generated header: edit below -->

## Evidence already available
`repos/aura-harness/docs/billing.md` records ENG47’s gate checklist and the limits of ENG41’s candidate checks and ENG39’s fallback identification. Requests for outstanding evidence have gone to all three owners. Reuse their records rather than repeating probes.

## Caller inventory
Trace user reads and writes, server-to-server traffic, webhooks and checkout navigation separately. Cite call sites and credential types, not credential values. Identify external callers that cannot be settled from the monorepo and ask for owner attestations or sanitized inventory. Gateway-only browser access remains a proposal.

## Verification and recovery
Inspect fixture wiring before running any test. Use only in-process mocks, explicitly isolated local fixtures, or owner-approved nonproduction targets, with no external side effects. Run available positive-path and configuration regression tests; distinguish those results from an actual signed-in gateway read and browser enforcement. Do not send requests to default URLs. For recovery, distinguish a disposable fixture reconciliation from a managed restore. Record the restore point, migration state, app compatibility, balances versus ledger and treatment of later events when evidence exists. Require separate evidence of artifact retention and restoration of gateway build settings.

## Decisions
Link the results from the existing checklist, with source revisions and limitations. Leave each unsupported gate open and name the exact scoped access or owner-provided evidence needed. No deployment, rollback, production data access or release decision is part of this work.
