---
name: Wrap desktop chat tables
overview: Lay out cells independently inside a shared pane-width budget in the native chat renderer.
created_at: 2026-12-07T16:53:53Z
author: a8e5d4041ff4c88f3d69199ba5d962a7b87152bea092bf320787f9096ad92741
model: chatgpt/gpt-6.2-astra
machine: aura-rus653-a8e5
todos:
- id: layout
  content: Fit columns and wrap cell layouts.
  status: pending
- id: verify
  content: Cover resize, alignment and long values; run checks and ship.
  status: pending
---

# Wrap desktop chat tables

Lay out cells independently inside a shared pane-width budget in the native chat renderer.

## Todos

- [ ] Fit columns and wrap cell layouts.
- [ ] Cover resize, alignment and long values; run checks and ship.

<!-- end of generated header: edit below -->

## Layout and verification
Use stable cell identifiers for selection and cached text layout. Measure each row by its tallest wrapped cell. Exercise the same environment-variable table at two widths, then run desktop checks and ship.
