---
name: Use POD context for Runpod availability
overview: Send the documented POD product with availability for all supported availability filters and pod preflight.
created_at: 2026-12-13T06:07:33Z
author: fc39af6879e0ec6e530279cc8c472cbd1fc0ca24b7da80fb3122d31fe8e575c5
model: chatgpt/gpt-6.3-astra
machine: aura-rus925-fc39
todos:
- id: patch
  content: Update the shared catalog helper and tests.
  status: pending
- id: verify
  content: Run crate checks and queue the patch.
  status: pending
---

# Use POD context for Runpod availability

Send the documented POD product with availability for all supported availability filters and pod preflight.

## Todos

- [ ] Update the shared catalog helper and tests.
- [ ] Run crate checks and queue the patch.

<!-- end of generated header: edit below -->

## Request contract
Runpod v2 requires product=POD with include=AVAILABILITY for cloud, count and minimum CUDA filters. Centralize those filters, leave bare listings unchanged, and verify outgoing HTTP queries using local stubs. Only attempt live verification with authorized access on patched code.
