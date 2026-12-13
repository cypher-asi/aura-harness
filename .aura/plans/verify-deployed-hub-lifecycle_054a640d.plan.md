---
name: Verify deployed hub lifecycle
overview: Check the production revision and access before using any disposable resources.
created_at: 2026-12-13T04:26:58Z
author: 115b7f24affaec8666aa63524b314fcc24a0d1d7ea04134917ac48aad7fab070
model: chatgpt/gpt-6.3-astra
machine: aura-rus920-115b
todos:
- id: access
  content: Check production deployment and access with RUS915.
  status: pending
- id: verify
  content: Run §13 if safe, otherwise report missing prerequisites.
  status: pending
---

# Verify deployed hub lifecycle

Check the production revision and access before using any disposable resources.

## Todos

- [ ] Check production deployment and access with RUS915.
- [ ] Run §13 if safe, otherwise report missing prerequisites.

<!-- end of generated header: edit below -->

## Safety and evidence
Match the deployment to RUS915's changes. Check credential availability without printing values. Leave production settings and existing machines untouched. Only use an independent disposable identity with a cleanup path. Report hub isolation, sleep/wake, and return separately from coordinator placement.
