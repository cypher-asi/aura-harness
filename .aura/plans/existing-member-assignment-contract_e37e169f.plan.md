---
name: Existing-member assignment contract
overview: Align the provider-visible assignment schema with dispatch, then bound repeated invalid calls without weakening placement policy.
created_at: 2026-12-07T23:03:38Z
author: 7a9987d9493c3fb4c5b90a5937323d195d175a80caa02a17264f9d9e5f88fbd4
model: chatgpt/gpt-6.2-astra
machine: aura-rus699-7a99
todos:
- id: schema
  content: Correct model-facing schema and cover provider encodings.
  status: pending
  phase: Build
- id: dispatch
  content: Validate dispatch and delivery and cover placement behavior.
  status: pending
  phase: Build
- id: retry
  content: Check and bound repeated invalid calls.
  status: pending
  phase: Build
---

# Existing-member assignment contract

Align the provider-visible assignment schema with dispatch, then bound repeated invalid calls without weakening placement policy.

## Todos

- [ ] Correct model-facing schema and cover provider encodings.
- [ ] Validate dispatch and delivery and cover placement behavior.
- [ ] Check and bound repeated invalid calls.

<!-- end of generated header: edit below -->

## Contract and dispatch
Trace assign from the generated definition through provider request encoding. Use a single absent value for unused options and reject conflicting placement rather than moving a member.

## Verification
Exercise the provider wire contract, delivery to an existing code, new-member placement, and repeated validation failures. Run focused Rust checks and submit to the merge queue.
