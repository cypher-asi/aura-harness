---
name: Private attachment round trip
overview: Audit the hub storage protocol, binary delivery and credential source. Cover verified gaps and provide an isolated operator acceptance test.
created_at: 2026-12-08T17:07:53Z
author: 8866428829a0a407e302bce3607ea3de3e5514e2bdc248f1c524a12766d0d8ee
model: chatgpt/gpt-6.2-astra
machine: aura-rus713-8866
todos:
- id: transport
  content: Audit and repair Blob wire protocol with tests.
  status: pending
- id: delivery
  content: Audit binary staging, forwarding and authorized materialization with tests.
  status: pending
- id: live
  content: Implement disposable operator smoke and document credential loading.
  status: pending
- id: ship
  content: Run checks and ship.
  status: pending
---

# Private attachment round trip

Audit the hub storage protocol, binary delivery and credential source. Cover verified gaps and provide an isolated operator acceptance test.

## Todos

- [ ] Audit and repair Blob wire protocol with tests.
- [ ] Audit binary staging, forwarding and authorized materialization with tests.
- [ ] Implement disposable operator smoke and document credential loading.
- [ ] Run checks and ship.

<!-- end of generated header: edit below -->

## Boundaries
Exercise application paths with synthetic bytes and loopback tests. Keep live verification opt-in with a unique, immutable object and scoped deletion; never inspect secrets or send channel messages.
