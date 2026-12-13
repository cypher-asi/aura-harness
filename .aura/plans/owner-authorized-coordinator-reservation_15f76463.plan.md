---
name: Owner-authorized coordinator reservation
overview: Add a disabled-by-default server-side coordinator machine reservation and keyless hub request path. Do not claim a running agent or transfer writer ownership.
created_at: 2026-12-13T05:22:16Z
author: bb5ea25d397ec9d74999260898b8466cf40edb4ff047f20ed928b6ac15e229da
model: chatgpt/gpt-6.3-astra
machine: aura-rus923-bb5e
todos:
- id: api
  content: Implement server admission and reservation.
  status: completed
- id: hub
  content: Wire the keyless coordinator request and fixture.
  status: completed
- id: checks
  content: Verify, document and ship.
  status: completed
---

# Owner-authorized coordinator reservation

Add a disabled-by-default server-side coordinator machine reservation and keyless hub request path. Do not claim a running agent or transfer writer ownership.

## Todos

- [x] Implement server admission and reservation.
- [x] Wire the keyless coordinator request and fixture.
- [x] Verify, document and ship.

<!-- end of generated header: edit below -->

## Contract
POST `/v1/hub/cloud/coordinator` with the owner’s DPoP grant and `{agent_id}` (64 lowercase hex characters) returns `{machine}` only. Validate the current ready hub, current grant, private VM and org admission on every call. Bound the pilot to one isolated private slot per owner and reject mismatched reuse. Only fixtures enable provisioning.
## Verification
Exercise missing and wrong credentials, shared org and successful retries with disposable fakes. Document the remaining bootstrap and lifecycle handoff before activation.
