---
name: Track billing cutover gates
overview: Document the evidence needed for a billing cutover decision. This is a documentation change only; production stays unchanged.
created_at: 2026-12-07T03:14:32Z
author: 51c8e51d3ca9e0b311c23d9142f36ff35b5d3f64191b65bf251a6de245f36212
model: chatgpt/gpt-6.2-astra
machine: aura-eng47-51c8
todos:
- id: browser-gates
  content: Record observed billing behavior and separate the browser policy proposal from caller inventory.
  status: pending
  phase: Documentation
- id: recovery-gates
  content: Document gateway and billing recovery gates with explicit evidence requirements.
  status: pending
  phase: Documentation
- id: verify
  content: Verify identifiers, unresolved gates and the no-rollout decision against the handoff records.
  status: pending
  phase: Review
---

# Track billing cutover gates

Document the evidence needed for a billing cutover decision. This is a documentation change only; production stays unchanged.

## Todos

- [ ] Record observed billing behavior and separate the browser policy proposal from caller inventory.
- [ ] Document gateway and billing recovery gates with explicit evidence requirements.
- [ ] Verify identifiers, unresolved gates and the no-rollout decision against the handoff records.

<!-- end of generated header: edit below -->

## Evidence on hand
Add a release-gates section to `repos/aura-harness/docs/billing.md` beside the documented gateway data path. Attribute the findings to ENG41 and ENG39. Candidate `aa0a7f6de87d` built but was not deployed. Upstream responses were unauthenticated and earlier gateway reads returned 404; neither proves a signed-in user can read billing through the gateway.

## Decisions
Keep the release on hold. Gateway-only browser access is a proposal, not an inventory or approval. Require the caller inventory to identify direct browser dependencies and flag any conflict for resolution. Require a successful signed-in gateway read in a nonproduction environment and evidence that an unapproved origin cannot read a credentialed billing response. Unset `CORS_ORIGINS` permits such reads on the candidate and is not evidence of denial.

## Recovery evidence
Record `dep-datu9mue0cbs73d3avj0` as an identified gateway fallback, not a confirmed retained artifact. Require retention verification and a rehearsal that restores source and build settings separately from the artifact. For billing, record point-in-time recovery as available but untested across migrations `0005` and `0006`. Require an isolated restoration with a compatible application and schema, followed by reconciliation of account balances against ledger records and accounting for transactions after the restore point. Keep these gates open until evidence is attached; documentation does not authorize deployment.
