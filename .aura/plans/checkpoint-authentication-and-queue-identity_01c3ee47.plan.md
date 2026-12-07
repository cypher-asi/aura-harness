---
name: Checkpoint authentication and queue identity
overview: Trace the two write paths independently, fix verified gaps, and separate fixture results from node recovery.
created_at: 2026-12-07T17:49:23Z
author: ecd1ef8f4e3e6aeffcbe191bc4d3a1203019f5bb32185b3362de4431b785c1fc
model: chatgpt/gpt-6.2-astra
machine: aura-rus657-ecd1
todos:
- id: auth
  content: Trace and fix checkpoint credential delivery with retry coverage.
  status: pending
- id: queue
  content: Trace and guard queue writes across resume with mismatch coverage.
  status: pending
- id: verify
  content: Review changes, verify, ship and report recovery limits.
  status: pending
---

# Checkpoint authentication and queue identity

Trace the two write paths independently, fix verified gaps, and separate fixture results from node recovery.

## Todos

- [ ] Trace and fix checkpoint credential delivery with retry coverage.
- [ ] Trace and guard queue writes across resume with mismatch coverage.
- [ ] Review changes, verify, ship and report recovery limits.

<!-- end of generated header: edit below -->

## Boundaries
Use only harness source and disposable local fixtures. Treat the repository ID as identity and names as labels; never infer where q19 landed from its resumed status. Leave landing cleanup to RUS655.

## Verification
Exercise unattended credential delivery and fail-closed destination checks after resume, then run focused checks and ship.
