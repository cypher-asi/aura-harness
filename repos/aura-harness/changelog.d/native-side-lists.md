### The desktop draws the side panels' one-line lists from what they show

##### Changed

- The desktop paints CHANNELS, AGENTS, ARCHIVE and INTEGRATIONS on the
  left and SANDBOX and PROCESSES on the right from what they show, as
  it paints MEMBERS and TRACE, pixel for pixel as before: under a menu,
  with a channel dragged, and with a fold chevron turning after a
  click. The terminal is unchanged.

##### Added

- A list's view (`aura_ui_terminal::view`) also holds a heading such as
  an ARCHIVE day, the tree lines of an archived agent's spawns, a
  roster row's code, what an empty list says, the item pinned under the
  list ("+ New channel", "+ New agent") and where a dragged channel
  lands (`ListRow`, `RowEnd`, `ListView::empty`, `ListView::pinned`,
  `ListView::drop`).
- Desktop screens of those six lists (hovered, under a menu, a channel
  dragged, scrolled, an archived agent's tree opened, a file shown and
  a folder opened in SANDBOX, and with nothing in them) painted both
  ways and compared pixel for pixel.
