---
name: Gate the tested landing on GitHub checks
overview: Read external check runs and commit statuses for the tested PR revision before moving the target.
created_at: 2026-12-08T01:35:56Z
author: c173e8293b50f7758e2ac8d8326988b9e37aa3214d9421ec652c09c9133eb37f
model: chatgpt/gpt-6.2-astra
machine: aura-rus706-c173
todos:
- id: api
  content: Add the check snapshot boundary and GitHub reader.
  status: pending
- id: gate
  content: Wait and validate before pushing the tested target.
  status: pending
- id: test
  content: Verify with deterministic fixtures and ship.
  status: pending
---

# Gate the tested landing on GitHub checks

Read external check runs and commit statuses for the tested PR revision before moving the target.

## Todos

- [ ] Add the check snapshot boundary and GitHub reader.
- [ ] Wait and validate before pushing the tested target.
- [ ] Verify with deterministic fixtures and ship.

<!-- end of generated header: edit below -->

## Landing policy
Poll exact-revision results, excluding the queue's own status. Allow time for delayed registration, bound the wait, and fail closed on errors. Keep the final PR-head and target fences.

## Verification
Exercise the reader, registration policy and landing decisions with offline fixtures. Run merge-queue tests, formatting and Clippy before shipping.
