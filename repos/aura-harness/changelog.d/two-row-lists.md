### The desktop draws the two-row lists from what they show

##### Changed

- The desktop paints a channel's MEMBERS and HISTORY, and MEMORY,
  WORKFLOWS and BENCH, from what they show, as it paints the other side
  lists, pixel for pixel as before, a row's second line included. The
  terminal is unchanged.

##### Added

- A list item's view can carry the marker after its name, its cloud and
  the row under its name, and a list can head a section with a blank
  row (`aura_ui_terminal::view::{ItemBadge, ItemCloud, SecondRow}`,
  `ListRow::Section`).
