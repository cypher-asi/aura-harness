---
name: Streaming interaction latency
overview: Measure terminal UI interactions across stream counts and history sizes, optimize repeated work, and verify behavior.
created_at: 2026-12-22T03:25:20Z
author: 63b1ccaa46c7389db5c3254958d42c17a337191030d9d19d02f8a5bacdc41e34
model: chatgpt/gpt-6.3-astra
machine: aura-vm-5c3ac764ee1e1a8ab75366b9d9100981-46
todos:
- id: measure
  content: Build a reproducible mixed benchmark and capture baseline.
  status: pending
- id: opt
  content: Reduce repeated work and cover correctness.
  status: pending
- id: verify
  content: Compare workloads, check and ship.
  status: pending
---

# Streaming interaction latency

Measure terminal UI interactions across stream counts and history sizes, optimize repeated work, and verify behavior.

## Todos

- [ ] Build a reproducible mixed benchmark and capture baseline.
- [ ] Reduce repeated work and cover correctness.
- [ ] Compare workloads, check and ship.

<!-- end of generated header: edit below -->

## Method
Extend the existing ignored load fixtures with timed interactions through TestBackend. Retain the baseline executable for paired comparisons, separating command cost from frame completion and measuring process memory.
## Validation
Preserve every command and render. Exercise changed paths with deterministic tests, run crate checks and ship through the queue only.
