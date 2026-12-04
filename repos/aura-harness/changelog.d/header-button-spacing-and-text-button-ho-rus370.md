### Even button spacing in headers, and text buttons hover like icon buttons

##### Fixed

- Buttons side by side in a header, such as the to-do drawer's and the
  queue panel's `+N more`, maximize and fold toggle, now leave the
  design system's one-column gap (`BUTTON_GAP`) between them. Before,
  they sat flush, so on the desktop neighbouring icon buttons' hover
  squares overlapped and the icons looked crammed together.
- On the desktop a text button (`+N more`, `less`, QUEUE and HOST
  actions, labelled copy buttons, `→ Send Now`) now lights with the
  same height and rounded corners as the icon buttons beside it. Before,
  its hover was a flat, square-cornered fill one row tall.
