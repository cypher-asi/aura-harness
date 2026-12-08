---
name: Diagnose workflow push rejections
overview: Surface reliable operator evidence without changing credentials or push authority.
created_at: 2026-12-07T23:37:48Z
author: aba11ba1e3ea57192dcbbd8418054791b4d20d9a55b2af86b80cab9bd662544d
model: chatgpt/gpt-6.2-astra
machine: aura-rus701-aba1
todos:
- id: trace
  content: Trace credential and rejection paths.
  status: pending
- id: fix
  content: Fix missing diagnostic evidence and test the behavior.
  status: pending
---

# Diagnose workflow push rejections

Surface reliable operator evidence without changing credentials or push authority.

## Todos

- [ ] Trace credential and rejection paths.
- [ ] Fix missing diagnostic evidence and test the behavior.

<!-- end of generated header: edit below -->

## Approach
Trace the shared push path and the installation token mint response. Report only known credential facts, with specific recovery steps for a workflow rejection. Exercise rejection and ordinary push behavior locally without touching zpay.
