---
name: Verify production Boxd holder access
overview: Use a private operator command rather than invoking the mutating hub route or exposing a lookup endpoint.
created_at: 2026-12-13T17:09:08Z
author: a7380a7c24836c7a4ccd534a3e9dfa5c6a89426c3dd71ba30ea6c61b50286622
model: chatgpt/gpt-6.3-astra
machine: aura-rus941-a738
todos:
- id: probe
  content: Add and test the read-only operator check.
  status: pending
- id: handoff
  content: Document and ship it, reporting the exact execution blocker.
  status: pending
---

# Verify production Boxd holder access

Use a private operator command rather than invoking the mutating hub route or exposing a lookup endpoint.

## Todos

- [ ] Add and test the read-only operator check.
- [ ] Document and ship it, reporting the exact execution blocker.

<!-- end of generated header: edit below -->

## Decision
No production operator session or Boxd credential is available here. Run a Rust example only in an authorized production environment, reusing Aura API's Boxd configuration, GetVm client and admission policy. Read the target privately and emit a fixed verdict only.
## Verification
Test redaction, failures and eligibility offline. Document the operator invocation and distinguish unavailable production authorization from Boxd denying access.
