### List headings, items and "+ New …" rows share one column, height and size

##### Changed

- On the desktop, a one-column mark in a list row's icon column (an
  agent's dot, the spinner, CHANNELS' `#`, AGENTS' `@`) is centred
  across the two-cell column, where the fold chevron and the other icons
  are drawn, so a collapsible heading's arrow lines up with the dots and
  marks under it. It sat half a cell to the left.
- A heading is painted as tall as a single-line row in every list: a
  channel's MEMBERS, HISTORY, QUEUE and TASKS drew it one line of a
  two-line or four-line item, a few pixels short.
- The pinned row under a list ("+ New channel", "+ New agent", …) is
  painted as tall as the rows above it, with the panel's borders on or
  off; it had a fixed height of its own, and a grid row's with the
  borders off. A menu over it stays where the grid has it.
- A terminal is unchanged.

##### Added

- `StatusIcon::hosted` and `ICON_MARK` (`aura_ui_widgets::components`)
  mark a one-column icon glyph for a front end that draws icons itself.
- `ListBand::single`, `ListBand::heads`, `ListBand::pinned` and
  `ListBand::kept_rows` tell the desktop which drawn rows are headings
  and that the row under the band is pinned; `ListView::heading_lines`,
  `ListRow::height` and `ListItem::height` count a list's lines without
  drawing them.
- Desktop tests measure the window's pixels: CHANNELS with a group and a
  channel's MEMBERS line their chevrons, marks and `+` up, and give their
  heading, items and pinned row one height and one size of text.
