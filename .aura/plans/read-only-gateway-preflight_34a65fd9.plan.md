---
name: Read-only gateway preflight
overview: Compare deployment evidence to the exact source tested without changing production.
created_at: 2026-12-07T04:55:25Z
author: 4df56920183436355c16909cc2ec4601274b3925ccbd78172a53b80db61ec95c
model: chatgpt/gpt-6.2-astra
machine: aura-eng54-4df5
todos:
- id: preflight
  content: Check source, health, deployment metadata and local tests.
  status: pending
---

# Read-only gateway preflight

Compare deployment evidence to the exact source tested without changing production.

## Todos

- [ ] Check source, health, deployment metadata and local tests.

<!-- end of generated header: edit below -->

## Verification
Read main from GitHub and deployment metadata from Render or its GitHub integration. Test a detached checkout locally and query public health. Distinguish observed state from missing evidence.
