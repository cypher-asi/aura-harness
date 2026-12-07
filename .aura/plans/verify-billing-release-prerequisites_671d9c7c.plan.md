---
name: Verify billing release prerequisites
overview: Reconcile ENG41’s findings with ENG39’s deployment and recovery evidence. Keep cutover on hold and make no production changes.
created_at: 2026-12-07T03:03:06Z
author: 47e096c1b1512e6011154954091a1d3549a9e5f04ceb29dd35418594a5e41f64
machine: local
todos:
- id: findings
  content: Consult ENG41’s existing findings and identify gaps with ENG39.
  status: completed
  phase: Evidence review
- id: compatibility
  content: 'Review authenticated read and origin evidence: both release gates blocked (ENG39 5ff993f8b65d; ENG41 c985e31f3000).'
  status: completed
  phase: Evidence review
- id: rollback
  content: 'Assess rollback evidence with ENG39: rollback blocked; no named owner, trigger, config snapshot or reconciled restore. Report no-cutover decision.'
  status: completed
  phase: Release decision
---

# Verify billing release prerequisites

Reconcile ENG41’s findings with ENG39’s deployment and recovery evidence. Keep cutover on hold and make no production changes.

## Todos

- [x] Consult ENG41’s existing findings and identify gaps with ENG39.
- [x] Review authenticated read and origin evidence: both release gates blocked (ENG39 5ff993f8b65d; ENG41 c985e31f3000).
- [x] Assess rollback evidence with ENG39: rollback blocked; no named owner, trigger, config snapshot or reconciled restore. Report no-cutover decision.

<!-- end of generated header: edit below -->

## Start with existing evidence
Obtain ENG41’s findings before any probes. With ENG39, match each result to the gateway and billing revisions and environment it covers. Use `repos/aura-harness/docs/billing.md` and `repos/aura-gateway/docs/api.md` as the expected contract, not proof of deployment. No application or configuration edits are planned.

## Check compatibility without production writes
The account GET can create an account. Prefer redacted evidence from existing authenticated traffic; fill gaps only in an isolated non-production environment with a pre-provisioned account. Check route status and response shape for each billing read, not just gateway health. Confirm the intended origin policy against effective configuration and existing evidence for allowed and disallowed origins.

## Establish recovery before a release decision
Ask ENG39 for the last known-good application and configuration revisions, rollback owner and trigger, data compatibility, and evidence of a successful recovery rehearsal. Report each prerequisite as verified or blocked with its evidence reference; do not deploy, restore, or switch traffic.
