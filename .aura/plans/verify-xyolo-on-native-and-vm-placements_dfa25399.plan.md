---
name: Verify XYOLO on native and VM placements
overview: Verify the unavailable menu choice against both execution paths without changing runner permissions. Report code evidence, disposable-fixture results, and any untested placement separately.
created_at: 2026-12-08T16:34:16Z
author: 71b54e970ee7dbaf348f55d72a5a8d55652522ff13e79f0a623b1c2d02afb633
model: chatgpt/gpt-6.2-astra
machine: aura-rus709-71b5
todos:
- id: menu
  content: Verify selection, parsing and saved approval behavior.
  status: pending
- id: placements
  content: Check native and guest boundaries with disposable fixtures and verify cleanup.
  status: pending
- id: report
  content: Document support and distinguish live results from code inspection.
  status: pending
---

# Verify XYOLO on native and VM placements

Verify the unavailable menu choice against both execution paths without changing runner permissions. Report code evidence, disposable-fixture results, and any untested placement separately.

## Todos

- [ ] Verify selection, parsing and saved approval behavior.
- [ ] Check native and guest boundaries with disposable fixtures and verify cleanup.
- [ ] Document support and distinguish live results from code inspection.

<!-- end of generated header: edit below -->

## What the menu proves
The XYOLO row in `crates/ui/aura-ui-terminal/src/app/dropdown.rs` is not an executor setting. Run its existing selection test and check that requesting XYOLO through the supported approval parser cannot create a persisted grant. Keep YOLO and the runner configuration unchanged.

## What the runners prove
Trace native executor construction in `crates/surface/aura-app/src/harness/kernel.rs` and guest executor construction in `crates/surface/aura-node/src/node/services.rs`. On disposable cloud infrastructure, exercise each runner's normal tool interface with an in-workspace positive control and an account-owned sibling fixture. Verify that selecting the unavailable row does not change the result or the saved approval after restart.

Use the boxd lifecycle and cleanup in `crates/surface/aura-app/tests/it/cloud_live.rs` for the real VM. Create both VM fixtures inside the guest; do not mount host paths or attempt a VM escape. For the native placement, explicitly select local execution on a disposable cloud machine. Record the placement, fixture outcome and cleanup for each. If credentials or suitable infrastructure are absent, report that placement as untested rather than substituting a fake provider result.

## Evidence to retain
Add missing regression coverage at the relevant UI or placement test boundary and record the per-placement support distinction in `docs/cli.md`. Do not add a host executor as part of this verification.
