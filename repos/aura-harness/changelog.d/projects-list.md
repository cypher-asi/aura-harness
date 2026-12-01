### The desktop draws PROJECTS from what it shows

##### Changed

- The desktop paints PROJECTS from what it shows, as it paints the other
  side lists, pixel for pixel as before, the tree, the blank row between
  projects and the buttons included. The terminal is unchanged.

##### Added

- A list item's view can carry the buttons drawn on it while the pointer
  is there, and the color of a name or an end that a row keeps
  (`aura_ui_terminal::view::{ItemButton, ListItem}`), and a list can
  leave a blank row (`ListRow::Blank`).
