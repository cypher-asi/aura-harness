---
name: Standalone gateway rename
overview: Rename the gateway in an isolated checkout of cypher-asi/aura-gateway, without deploying or shipping to the harness.
created_at: 2026-12-07T17:24:55Z
author: 77dec51cc7cd57491f03bde772e35fd7be20e99c9efa8a107ada5dd56054717f
model: chatgpt/gpt-6.2-astra
machine: aura-rus656-77de
todos:
- id: rename
  content: Update gateway sources and manifests in the standalone checkout.
  status: pending
- id: verify
  content: Verify and deliver the standalone commit.
  status: pending
---

# Standalone gateway rename

Rename the gateway in an isolated checkout of cypher-asi/aura-gateway, without deploying or shipping to the harness.

## Todos

- [ ] Update gateway sources and manifests in the standalone checkout.
- [ ] Verify and deliver the standalone commit.

<!-- end of generated header: edit below -->

## Scope
Audit tracked files on gateway main. Rename owned crate names, binary, logging and docs together. Preserve authentication and versioned billing identifiers where a rename would change external contracts.

## Delivery
Run format, lint and test checks and audit remaining names. Keep a portable bundle if gateway publication is unavailable.
