### Borders by side, rich text and a tab strip's accent

##### Added

- `Sides` and `Declarations::border_sides`: a border runs along the sides
  a rule names, so a rule is one side of a box and a frame may be open.
- Rich text: `Node::rich` with `Run`s (a colour, a backdrop, `Marks` and
  an underline colour of their own) laid out as one line and painted as
  `Item::Runs`.
- `zui_kit::TabsAccent` and `AccentSpan`: a tab strip's accent in
  tab-index space, swiping to the shown tab on the standard motion;
  `TabsState::accent` follows the selection.
