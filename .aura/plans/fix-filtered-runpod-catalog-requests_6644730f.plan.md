---
name: Fix filtered RunPod catalog requests
overview: Set the required availability query in the shared catalog request and verify both callers using local HTTP stubs.
created_at: 2026-12-13T05:36:50Z
author: fc39af6879e0ec6e530279cc8c472cbd1fc0ca24b7da80fb3122d31fe8e575c5
model: chatgpt/gpt-6.3-astra
machine: aura-rus925-fc39
todos:
- id: fix
  content: Fix the shared query and cover both callers.
  status: pending
- id: ship
  content: Check and submit the harness change.
  status: pending
---

# Fix filtered RunPod catalog requests

Set the required availability query in the shared catalog request and verify both callers using local HTTP stubs.

## Todos

- [ ] Fix the shared query and cover both callers.
- [ ] Check and submit the harness change.

<!-- end of generated header: edit below -->

## Scope
Add `include=AVAILABILITY` for cloud or count filters without changing spend checks or unfiltered requests. Check the outgoing query in listing and preflight tests. Run crate checks and queue the harness change without calling RunPod.
