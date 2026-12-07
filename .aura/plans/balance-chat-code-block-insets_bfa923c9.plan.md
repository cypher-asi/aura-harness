---
name: Balance chat code-block insets
overview: Give the language label and copy icon the same internal breathing room above them that the code has below it, without changing surrounding chat margins.
created_at: 2026-12-07T00:50:13Z
author: 13822673946582a6e1238c76afa7e6528986eab42ecd3d0e351cc3d44712371b
model: chatgpt/gpt-6.2-astra
machine: aura-rus632-1382
todos:
- id: layout
  content: Inset the header and copy target inside the native code box.
  status: pending
  phase: Layout
- id: tests
  content: Cover labeled and unlabeled fences with rendered regression checks.
  status: pending
  phase: Verification
- id: ship
  content: Inspect a native render, run checks, add the changelog and ship.
  status: pending
  phase: Verification
---

# Balance chat code-block insets

Give the language label and copy icon the same internal breathing room above them that the code has below it, without changing surrounding chat margins.

## Todos

- [ ] Inset the header and copy target inside the native code box.
- [ ] Cover labeled and unlabeled fences with rendered regression checks.
- [ ] Inspect a native render, run checks, add the changelog and ship.

<!-- end of generated header: edit below -->

## Header placement
In `repos/aura-harness/crates/surface/aura-desktop/src/chat/code.rs`, `Cursor::code` starts both the label and the copy button at the rounded box’s top edge. Keep that edge and both external half-line margins unchanged. Use the existing bottom inset (`space.line`) at both ends: advance the cursor by that inset before painting the header, then place the square copy target and its icon at that same header origin, even without a label. Keep the existing gap from the header to the first code row.

## Verification
Replace the height-only assertion in `code_look_tests.rs` with rendered geometry checks for bash, another language, and an unlabeled fence. Check the header and last code row against the painted bounds, and exercise the copy hit target. Inspect a native render with surrounding prose; the referenced upload was not present in the checkout. Run desktop tests, formatting and Clippy before shipping with a changelog entry.
