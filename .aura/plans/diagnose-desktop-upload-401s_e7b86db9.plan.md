---
name: Diagnose desktop upload 401s
overview: Compare the rejected PUT with one bounded GET /v1/me using the exact same sensitive header and client.
created_at: 2026-12-13T05:20:55Z
author: 9abf788a7d6d874f95f7a688461b3a2345d6479cdfa905ab98e6a43955e269bf
model: chatgpt/gpt-6.3-astra
machine: aura-rus922-9abf
todos:
- id: probe
  content: Implement the same-session comparison.
  status: pending
- id: fixtures
  content: Exercise classifications and redaction.
  status: pending
- id: docs
  content: Document interpretation and live checks.
  status: pending
- id: ship
  content: Check and queue the changes.
  status: pending
---

# Diagnose desktop upload 401s

Compare the rejected PUT with one bounded GET /v1/me using the exact same sensitive header and client.

## Todos

- [ ] Implement the same-session comparison.
- [ ] Exercise classifications and redaction.
- [ ] Document interpretation and live checks.
- [ ] Check and queue the changes.

<!-- end of generated header: edit below -->

## Behavior
Keep the original unauthorized error and local copy. Emit a structured warning with statuses, classification and strictly filtered correlation IDs only. Treat unexpected responses and network failures as inconclusive.
## Verification
Exercise disposable loopback fixtures, check formatting, tests and lint, then queue. Leave deployed session verification to a signed-in desktop.
