---
name: One merge runner start and safe recovery
overview: Resolve managed runners from authorized release state and make coordinator operation independent of provisioning.
created_at: 2026-12-22T03:20:22Z
author: c93f138961d3697dae9b3c4ae3c19cbeed89656e0b2535493d8b9b7952b9ebb2
model: chatgpt/gpt-6.3-astra
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-42
todos:
- id: api
  content: Simplify managed release selection and errors.
  status: pending
- id: local
  content: Unify coordinator start and recovery.
  status: pending
- id: client
  content: Display actionable safe errors and test the client.
  status: pending
- id: ship
  content: Document, verify and ship.
  status: pending
---

# One merge runner start and safe recovery

Resolve managed runners from authorized release state and make coordinator operation independent of provisioning.

## Todos

- [ ] Simplify managed release selection and errors.
- [ ] Unify coordinator start and recovery.
- [ ] Display actionable safe errors and test the client.
- [ ] Document, verify and ship.

<!-- end of generated header: edit below -->

## Decisions
Use only authorized runner grants and approved releases. Distinguish missing setup from conflicting or disabled state with bounded, public error codes. Keep the existing lease and durable queue as the authority, not a successful machine request.
## Verification
Exercise refusal, retry, and restart locally with fixtures. Run formatting, Clippy and focused tests and submit via the merge queue. No live operations.
