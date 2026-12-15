### Placed nodes and text alignment

##### Added

- `Node::place` puts a node at a rectangle its logic worked out, from
  its parent's corner and out of the flow, as CSS's absolute position.
- `text_align` (start, centre, end) is an inherited style property, and
  a display list's text runs carry it.

##### Changed

- `docs/design.md` records batch 3 of the AURA migration (window
  chrome) and its decisions.
