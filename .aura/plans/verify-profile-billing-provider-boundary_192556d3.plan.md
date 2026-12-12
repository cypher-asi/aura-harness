---
name: Verify Profile billing provider boundary
overview: Preserve existing behavior where verified and keep the ZERO Payments cutover blocked until its contract is available.
created_at: 2026-12-07T06:15:35Z
author: 6142ce6c8a60d9f73d57eb642f39d98bd901989e5567045f881eabaefc145fb4
model: chatgpt/gpt-6.2-astra
machine: aura-rus645-6142
todos:
- id: gateway
  content: Harden gateway upstream behavior.
  status: pending
- id: desktop
  content: Secure existing desktop hosted flow.
  status: pending
- id: verify
  content: Exercise isolated integration and document remaining gates.
  status: pending
---

# Verify Profile billing provider boundary

Preserve existing behavior where verified and keep the ZERO Payments cutover blocked until its contract is available.

## Todos

- [ ] Harden gateway upstream behavior.
- [ ] Secure existing desktop hosted flow.
- [ ] Exercise isolated integration and document remaining gates.

<!-- end of generated header: edit below -->

## Provider evidence
The supplied repository is not readable with this runner's GitHub access. Do not equate the old billing service routes, credentials or plan prices with ZERO Payments. Seek authoritative source access.

## Safe changes
Review gateway error and credential boundaries, limit hosted navigation to verified Stripe destinations, and exercise the real app client through a local gateway and synthetic provider. Keep existing deployment settings unchanged.

## Release
Document test scope, outstanding contract and sandbox requirements, and rollback gates. Never send live requests with credentials.
