---
name: Diagnose managed runner switch failures
overview: Classify failures at their API boundary and tie them to a desktop-generated request reference. Remove redundant startup work while preserving ownership checks.
created_at: 2026-12-22T20:16:51Z
author: f2e8851ebf8ba574b49da20390bfc0040d24db355326490adbaa151d866cfdf9
model: chatgpt/gpt-6.3-astra
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-52
todos:
- id: api
  content: Classify runner checks and correlate failures.
  status: pending
- id: desktop
  content: Render safe advice and simplify startup.
  status: pending
- id: tests
  content: Verify and queue both changes.
  status: pending
---

# Diagnose managed runner switch failures

Classify failures at their API boundary and tie them to a desktop-generated request reference. Remove redundant startup work while preserving ownership checks.

## Todos

- [ ] Classify runner checks and correlate failures.
- [ ] Render safe advice and simplify startup.
- [ ] Verify and queue both changes.

<!-- end of generated header: edit below -->

## Contract
Use fixed runner codes and a random client correlation reference. Show local advice only, including for old APIs and malformed replies. Keep authorization, process fencing and Git lease checks authoritative.
## Verification
Exercise synthetic API and desktop responses, run both projects’ checks and submit without production access.
