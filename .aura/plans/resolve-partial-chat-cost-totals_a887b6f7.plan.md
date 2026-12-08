---
name: Resolve partial chat cost totals
overview: Trace the session footer to recorded calls and price only usage supported by evidence.
created_at: 2026-12-07T05:59:10Z
author: 077310c7c4288416eb656ac2909508b57a2a052e95f6597caf740bce6231ae0f
model: chatgpt/gpt-6.2-astra
machine: aura-rus644-0773
todos:
- id: pricing
  content: Verify and fix model-rate resolution.
  status: pending
- id: history
  content: Recover costs from available history.
  status: pending
- id: display
  content: Explain estimated and missing costs in the footer and test.
  status: pending
---

# Resolve partial chat cost totals

Trace the session footer to recorded calls and price only usage supported by evidence.

## Todos

- [ ] Verify and fix model-rate resolution.
- [ ] Recover costs from available history.
- [ ] Explain estimated and missing costs in the footer and test.

<!-- end of generated header: edit below -->

## Approach
Check model identification and published rates independently of the current selection. Reconcile available history without replacing authoritative totals. Exercise mixed and incomplete records in the chat display and keep billing untouched.
