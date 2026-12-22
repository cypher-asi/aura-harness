---
name: Safe managed runner refusals
overview: Compare the desktop runner request with aura-api and retain only recognized status/code pairs in candidate failures.
created_at: 2026-12-22T18:49:36Z
author: f2e8851ebf8ba574b49da20390bfc0040d24db355326490adbaa151d866cfdf9
model: chatgpt/gpt-6.3-astra
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-52
todos:
- id: compare
  content: Verify authentication, request scope and error envelope.
  status: pending
- id: implement
  content: Decode approved candidate refusals and exercise malformed and secret-bearing responses.
  status: pending
- id: check
  content: Run formatting, lint and tests and submit.
  status: pending
---

# Safe managed runner refusals

Compare the desktop runner request with aura-api and retain only recognized status/code pairs in candidate failures.

## Todos

- [ ] Verify authentication, request scope and error envelope.
- [ ] Decode approved candidate refusals and exercise malformed and secret-bearing responses.
- [ ] Run formatting, lint and tests and submit.

<!-- end of generated header: edit below -->

## Approach
Use the existing bounded response reader and fixed desktop messages. Preserve generic fallbacks, fresh sign-in handling and unrelated VM behavior. Verify with synthetic responses only, then run crate checks and queue the change.
