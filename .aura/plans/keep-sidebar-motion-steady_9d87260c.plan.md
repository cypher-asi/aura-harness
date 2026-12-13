---
name: Keep sidebar motion steady
overview: Separate visible spinner timing from the load-sensitive redraw schedule.
created_at: 2026-12-13T17:04:21Z
author: f75f41c4810647a207cbc0a69a32548135c0daefdb130be7fb38525573cc0a70
model: chatgpt/gpt-6.3-astra
machine: aura-rus939-f75f
todos:
- id: test
  content: Reproduce pace changes in desktop shell tests.
  status: pending
- id: motion
  content: Make visible motion time-based and verify idle and late frames.
  status: pending
---

# Keep sidebar motion steady

Separate visible spinner timing from the load-sensitive redraw schedule.

## Todos

- [ ] Reproduce pace changes in desktop shell tests.
- [ ] Make visible motion time-based and verify idle and late frames.

<!-- end of generated header: edit below -->

## Approach
Use the existing desktop frame path and monotonic clock. Preserve bounded progress after stalls and idle deadlines. Compare the same simulated times with and without scroll redraws.
