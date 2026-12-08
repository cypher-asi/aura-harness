---
name: Explicit path-scoped local stash
overview: Route manual stash requests through the coordinator’s local checkout worker. Refuse ambiguous inputs or unsafe repository state and report the exact stash commit.
created_at: 2026-12-08T01:44:04Z
author: 9789f8373b27f6e19d8d7c580bf097e644ac47bb465e1646627903af2ebaa73a
model: chatgpt/gpt-6.2-astra
machine: aura-rus708-9789
todos:
- id: core
  content: Implement guarded stash with recoverable identity.
  status: pending
- id: route
  content: Wire coordinator schema and worker dispatch.
  status: pending
- id: verify
  content: Verify disposable fixtures, update documentation, and ship.
  status: pending
---

# Explicit path-scoped local stash

Route manual stash requests through the coordinator’s local checkout worker. Refuse ambiguous inputs or unsafe repository state and report the exact stash commit.

## Todos

- [ ] Implement guarded stash with recoverable identity.
- [ ] Wire coordinator schema and worker dispatch.
- [ ] Verify disposable fixtures, update documentation, and ship.

<!-- end of generated header: edit below -->

## Safety
Use literal paths, require a nonempty selection, and serialize against harness checkout operations. Leave background sync unchanged. Test against temporary repositories only.
