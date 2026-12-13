---
name: Verify sidebar motion during sustained chat scroll
overview: Exercise the existing motion fix in a disposable busy desktop chat and compare painted spinner positions with the stationary chat.
created_at: 2026-12-13T17:17:58Z
author: f75f41c4810647a207cbc0a69a32548135c0daefdb130be7fb38525573cc0a70
model: chatgpt/gpt-6.3-astra
machine: aura-rus939-f75f
todos:
- id: probe
  content: Add a rendered regression test with sustained wheel input.
  status: pending
- id: verify
  content: Run desktop tests and lint, and queue the regression.
  status: pending
---

# Verify sidebar motion during sustained chat scroll

Exercise the existing motion fix in a disposable busy desktop chat and compare painted spinner positions with the stationary chat.

## Todos

- [ ] Add a rendered regression test with sustained wheel input.
- [ ] Run desktop tests and lint, and queue the regression.

<!-- end of generated header: edit below -->

## Method
Drive the desktop shell’s real wheel handler over a long disposable conversation. Compare 60 Hz shell frames at rest and scrolling under load. Check chat displacement, indicator placement and glyph changes without a live account or display.
