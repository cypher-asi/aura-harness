---
name: Target grouped desktop disclosures by step
overview: Carry the terminal's existing step identities into the desktop hit map and use the same rendered details and expansion state.
created_at: 2026-12-07T05:57:13Z
author: 717744b7ca1b4d0de434c57451c33cb76a5327c299707c900839c8494d93ef88
model: chatgpt/gpt-6.2-astra
machine: aura-rus642-7177
todos:
- id: model
  content: Expose the grouped row targets and action in the shared model.
  status: pending
- id: desktop
  content: Wire native arrow hits to those actions.
  status: pending
- id: test
  content: Cover successful and failed call clicks and run checks.
  status: pending
---

# Target grouped desktop disclosures by step

Carry the terminal's existing step identities into the desktop hit map and use the same rendered details and expansion state.

## Todos

- [ ] Expose the grouped row targets and action in the shared model.
- [ ] Wire native arrow hits to those actions.
- [ ] Cover successful and failed call clicks and run checks.

<!-- end of generated header: edit below -->

## Implementation
Expose grouped step row positions and stable message IDs. Limit each native click target to the disclosure arrow, leaving the rest of the text selectable. Exercise clicks through the native hit map and verify both outcomes after redraw.
